import type { MotorState, SystemStatus } from "./types";

const DEFAULT_TRAVEL_S = 50;
const MIN_TRAVEL_S = 3;

export type CalMode = "off" | "top" | "bottom";

/**
 * The board keeps the basket's estimated depth and the calibration (how long a full trip takes) in
 * its flash, so every phone sees the same values. This model mirrors them from the status the page
 * polls, and between polls advances the depth locally so the basket moves smoothly.
 *
 * Calibration: mark the top (the board starts timing), lower to the ground, mark the bottom (the
 * board stores the measured time). The first time the board is used it starts on its own.
 */
class Winch {
  /** 0 = at the balcony, 100 = on the ground. */
  position = $state(0);
  /** Seconds a full trip takes; 0 = the board was never calibrated. */
  travelS = $state(0);
  /** The board is timing the trip (the top has been marked). */
  calibrating = $state(false);
  /** Seconds lowered since the top mark. */
  calS = $state(0);
  /** Calibration step 1: asking the user to bring the basket to the top. */
  atTopStep = $state(false);
  motor: MotorState = "idle";
  private seen = false;

  get calibrated(): boolean {
    return this.travelS > 0;
  }

  get mode(): CalMode {
    return this.calibrating ? "bottom" : this.atTopStep ? "top" : "off";
  }

  get canMarkBottom(): boolean {
    return this.calS >= MIN_TRAVEL_S;
  }

  /** Take the board's values. Call whenever a new status arrives. */
  sync(s: SystemStatus) {
    this.position = s.position;
    this.travelS = s.travel_s;
    this.calibrating = s.calibrating;
    this.calS = s.cal_s;
    this.motor = s.motor_state;
    if (!this.seen) {
      this.seen = true;
      if (!this.calibrated && !this.calibrating) this.atTopStep = true;
    }
    if (this.calibrating) this.atTopStep = false;
  }

  /** Advance by `dt` seconds between status polls. */
  tick(dt: number) {
    const dir = this.motor === "lowering" ? 1 : this.motor === "raising" ? -1 : 0;
    if (!dir) return;
    const rate = 100 / (this.travelS || DEFAULT_TRAVEL_S);
    this.position = Math.min(100, Math.max(0, this.position + dir * rate * dt));
    if (this.calibrating) this.calS = Math.max(0, this.calS + dir * dt);
  }

  private async post(step: "top" | "bottom" | "cancel") {
    const res = await fetch(`/api/calibrate/${step}`, { method: "POST" });
    if (!res.ok) throw new Error((await res.text()) || "Calibration failed.");
    this.sync((await res.json()) as SystemStatus);
  }

  startCalibration() {
    this.atTopStep = true;
  }

  /** Step 1: the basket is at the top. */
  async markTop() {
    await this.post("top");
    this.atTopStep = false;
  }

  /** Step 2: the basket is on the ground; the board stores the measured time. */
  async markBottom() {
    await this.post("bottom");
  }

  async cancel() {
    this.atTopStep = false;
    if (this.calibrating) await this.post("cancel");
  }
}

export const winch = new Winch();
