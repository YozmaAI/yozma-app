import { type PaymentProvider, openSalesChat, payForPlan } from "./api";

export type PaidPlan = "plus" | "pro";
export type Checkout = PaymentProvider | "telegram";

/** What a backend older than RunPay says: no word about it at all. */
type PaymentFlags = { runpayEnabled?: boolean; paymentsEnabled?: boolean };

export function checkoutOptions(profile: PaymentFlags): readonly Checkout[] {
  if (profile.runpayEnabled) return ["runpay"];
  return profile.paymentsEnabled ? ["payme", "click"] : ["telegram"];
}

export function needsUpgradeConfirmation(current: string, plan: PaidPlan): boolean {
  return current === "plus" && plan === "pro";
}

export const ACCOUNT_CHANGED = "yozma-account-changed";

export function refreshProfiles() {
  window.dispatchEvent(new Event(ACCOUNT_CHANGED));
}

export async function openCheckout(plan: PaidPlan, checkout: Checkout) {
  if (checkout === "telegram") await openSalesChat();
  else await payForPlan(plan, checkout);
  // Opening the browser is not proof of payment. Ask the server when the user returns,
  // even if the plans dialog has since closed. Repeated launches share one listener.
  window.addEventListener("focus", refreshProfiles, { once: true });
}
