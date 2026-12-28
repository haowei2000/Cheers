export enum InteractionState {
  Pending = "pending",
  Resolved = "resolved",
  Cancelled = "cancelled",
  Expired = "expired",
}

export enum DeliveryState {
  Pending = "pending",
  Delivered = "delivered",
  Failed = "failed",
}

export interface InteractionCardData {
  interaction_id?: string;
  interaction_state?: InteractionState;
  expires_at?: string;
  delivery_state?: DeliveryState | null;
}

export function terminalLabel(data: InteractionCardData): string | undefined {
  switch (data.interaction_state) {
    case InteractionState.Cancelled:
      return "Cancelled";
    case InteractionState.Expired:
      return "Expired";
  }
}
