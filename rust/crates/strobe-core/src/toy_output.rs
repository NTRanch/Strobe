//! The toy-output seam (W4/D6 + ADAPT-SPEC A2, G1 raw-route
//! migration). The transport (ache, over `ache.game/v1`, driven by
//! the `strobe-ache` crate) sits behind this trait; Core owns only
//! the scene-value law:
//!
//! scene value = curve × tier fraction, 0.0 while the master
//! switch is off.
//!
//! The tier fraction is A2's consent rule in arithmetic (Strobe's
//! content law): the normalized scene value can never exceed the
//! fraction of the deepest tier her corruption has unlocked this
//! session. There is deliberately NO player-ceiling parameter and
//! NO 0..=20 scaling here any more: ceilings belong to ache's
//! operator config (`max_strength` / `ceiling_percent` in the
//! ache server config), where an over-ceiling event is refused by
//! ache, never clamped by the game.

use crate::session::Session;

/// A destination for toy scene-value samples.
pub trait ToyOutput {
    /// Deliver one normalized scene value, nominally 0..=1
    /// (the value [`ToyCurve::scene_value`] produces).
    fn send(&mut self, value: f64);

    /// Stop all output now. Synchronous by contract.
    fn stop_all(&mut self);
}

/// Pure scene-value computation for the D6/A2 curve.
pub struct ToyCurve;

impl ToyCurve {
    /// The unified intensity scale ceiling, documented for the
    /// estate: ache maps a normalized scene value onto a device
    /// strength in 0..=`MAX_INTENSITY` through the operator's
    /// `max_strength` config. Strobe itself no longer scales to
    /// this range; it emits normalized values only.
    pub const MAX_INTENSITY: i32 = 20;

    /// Compute the normalized scene value to stream to ache.
    ///
    /// - `master_on`: the game-side master switch.
    /// - `curve_value`: D6 curve output, nominally 0..=1
    ///   (music layer × judgement layer, computed by the caller).
    ///   It is clamped to 0..=1 here — the curve is Strobe's own
    ///   authored quantity, so its range is Strobe's to enforce.
    /// - `unlocked_tier`: deepest tier her corruption has unlocked
    ///   this session, clamped to 0..=`Session::MAX_TIER`.
    ///
    /// Returns 0.0 when the master is off; otherwise
    /// `curve.clamp(0,1) * tier/MAX_TIER`. Nothing in Strobe
    /// softens a value beyond this: a full curve at full tier
    /// yields exactly 1.0, and refusing anything above an
    /// operator ceiling is ache's job, not the game's.
    #[must_use]
    pub fn scene_value(master_on: bool, curve_value: f64, unlocked_tier: i32) -> f64 {
        if !master_on {
            return 0.0;
        }
        let tier = unlocked_tier.clamp(0, Session::MAX_TIER);
        curve_value.clamp(0.0, 1.0) * (f64::from(tier) / f64::from(Session::MAX_TIER))
    }

    /// The tier fraction for a tier: tier t of `MAX_TIER` permits
    /// t/`MAX_TIER` of the normalized scale. Tier 0 is touch-free.
    #[must_use]
    pub fn tier_fraction(unlocked_tier: i32) -> f64 {
        let tier = unlocked_tier.clamp(0, Session::MAX_TIER);
        f64::from(tier) / f64::from(Session::MAX_TIER)
    }
}

/// A toy output that does nothing. The default everywhere: a build
/// without a connected ache link is silent by construction.
#[derive(Clone, Copy, Debug, Default)]
pub struct NullToyOutput;

impl ToyOutput for NullToyOutput {
    fn send(&mut self, _value: f64) {}

    fn stop_all(&mut self) {}
}
