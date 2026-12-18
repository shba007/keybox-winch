export type MotorState = "idle" | "lowering" | "stopped" | "raising";

export interface SystemStatus {
  unlocked: boolean;
  session_remaining_s: number;
  motor_state: MotorState;
  motor_remaining_s: number;
  /** Estimated basket depth kept by the board: 0 = balcony, 100 = ground. */
  position: number;
  /** Seconds a full trip takes, as calibrated and stored on the board; 0 = never calibrated. */
  travel_s: number;
  calibrating: boolean;
  /** Seconds lowered since the calibration's "top" mark. */
  cal_s: number;
}
