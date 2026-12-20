import { describe, expect, it } from "vitest";
import { buyLabel, checkoutOptions, needsUpgradeConfirmation, payable } from "./billing";

describe("what a plan can be bought with", () => {
  it("offers RunPay alone when it is on, whatever the older pages say", () => {
    expect(checkoutOptions({ runpayEnabled: true, paymentsEnabled: false })).toEqual(["runpay"]);
    expect(checkoutOptions({ runpayEnabled: true, paymentsEnabled: true }), "one button, not three").toEqual(["runpay"]);
  });

  it("keeps Payme and Click for a backend that has only them", () => {
    expect(checkoutOptions({ runpayEnabled: false, paymentsEnabled: true })).toEqual(["payme", "click"]);
  });

  it("falls back to the owner's chat when nothing is online", () => {
    expect(checkoutOptions({ runpayEnabled: false, paymentsEnabled: false })).toEqual(["telegram"]);
    expect(checkoutOptions({}), "a backend older than RunPay says nothing about it").toEqual(["telegram"]);
  });
});

describe("when Pro is bought over Plus", () => {
  it("asks first, because the days left on Plus are dropped", () => {
    expect(needsUpgradeConfirmation("plus", "pro")).toBe(true);
  });

  it("asks nothing for the same plan or from Free", () => {
    expect(needsUpgradeConfirmation("plus", "plus")).toBe(false);
    expect(needsUpgradeConfirmation("pro", "pro")).toBe(false);
    expect(needsUpgradeConfirmation("free", "plus")).toBe(false);
    expect(needsUpgradeConfirmation("free", "pro")).toBe(false);
  });
});

describe("what the plans offer to whom", () => {
  it("never sells a smaller plan over a bigger one", () => {
    expect(payable("free")).toEqual(["plus", "pro"]);
    expect(payable("plus")).toEqual(["plus", "pro"]);
    expect(payable("pro"), "Plus over Pro is not offered").toEqual(["pro"]);
    expect(payable("custom")).toEqual([]);
  });

  it("calls the current plan's button extend, never buy", () => {
    expect(buyLabel("plus", "plus")).toBe("billing.renew");
    expect(buyLabel("pro", "pro")).toBe("billing.renew");
    expect(buyLabel("plus", "pro")).toBe("billing.buy");
    expect(buyLabel("free", "plus")).toBe("billing.buy");
  });
});
