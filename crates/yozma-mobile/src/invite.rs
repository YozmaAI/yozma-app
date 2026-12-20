//! Inviting friends: the account's code and link, what inviting has earned, and a friend's code
//! typed in by hand. The same backend calls as the desktop's invite window.

use crate::{MobileError, Yozma};
use yozma_cloud::Referral;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct InviteInfo {
    /// Off on the backend: the app shows nothing about inviting.
    pub enabled: bool,
    /// `discount` (the default): a friend who buys gives the inviter a discount on their next payment.
    /// `words` gives both friends words; `plus_trial` gives the inviter a Pro week after a few friends.
    pub mode: String,
    pub code: String,
    pub link: String,
    pub invited: u64,
    pub qualified: u64,
    pub reward_words: u64,
    pub bonus_words: u64,
    pub trial_friends: u64,
    pub trial_days: u64,
    pub trial_words: u64,
    pub trial_granted: bool,
    /// In the `discount` mode: the percent each friend who buys gives, how many bought, and the
    /// discounts waiting for this account's next payments.
    pub discount_percent: u64,
    pub discount_bought: u64,
    pub discount_available: u64,
    /// A friend's code can still be typed in: in the first days, and only once.
    pub can_enter_code: bool,
    pub invited_by: bool,
}

impl From<Referral> for InviteInfo {
    fn from(referral: Referral) -> Self {
        Self {
            enabled: referral.enabled,
            mode: referral.mode,
            code: referral.code,
            link: referral.link,
            invited: referral.invited,
            qualified: referral.qualified,
            reward_words: referral.reward_words,
            bonus_words: referral.bonus_words,
            trial_friends: referral.trial.friends,
            trial_days: referral.trial.days,
            trial_words: referral.trial.words,
            trial_granted: referral.trial.granted,
            discount_percent: referral.discount.as_ref().map_or(0, |discount| discount.percent),
            discount_bought: referral.discount.as_ref().map_or(0, |discount| discount.bought),
            discount_available: referral.discount.as_ref().map_or(0, |discount| discount.available),
            can_enter_code: referral.can_enter_code,
            invited_by: referral.invited_by,
        }
    }
}

#[uniffi::export]
impl Yozma {
    /// This account's invite code and link. The backend makes the code the first time. Blocks.
    pub fn invite(&self) -> Result<InviteInfo, MobileError> {
        Ok(self.runtime.block_on(self.cloud.referral())?.into())
    }

    /// A friend's code typed in by hand. Every refusal is `Invalid`. Blocks.
    pub fn enter_invite_code(&self, code: String) -> Result<InviteInfo, MobileError> {
        let code = code.trim();
        if code.is_empty() {
            return Err(MobileError::Invalid);
        }
        Ok(self.runtime.block_on(self.cloud.enter_referral(code))?.into())
    }
}
