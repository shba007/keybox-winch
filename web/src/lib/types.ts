export type MotorState = "idle" | "lowering" | "stopped" | "raising";

export interface SystemStatus {
  unlocked: boolean;
  session_remaining_s: number;
  motor_state: MotorState;
  motor_remaining_s: number;
}
