import { type PaymentProvider, openSalesChat, payForPlan } from "./api";

export type PaidPlan = "plus" | "pro";
export type Checkout = PaymentProvider | "telegram";

/** What a backend older than RunPay says: no word about it at all. */
type PaymentFlags = { runpayEnabled?: boolean; paymentsEnabled?: boolean };

export function checkoutOptions(profile: PaymentFlags): readonly Checkout[] {
  if (profile.runpayEnabled) return ["runpay"];
  return profile.paymentsEnabled ? ["payme", "click"] : ["telegram"];
}

/** What can be bought now. Never a smaller plan over a bigger one: its month would only wait behind it. */
export function payable(plan: string): PaidPlan[] {
  if (plan === "free" || plan === "plus") return ["plus", "pro"];
  return plan === "pro" ? ["pro"] : [];
}

/** The current plan is extended, never bought a second time; any other plan is bought. */
export function buyLabel(current: string, plan: PaidPlan): "billing.renew" | "billing.buy" {
  return current === plan ? "billing.renew" : "billing.buy";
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
