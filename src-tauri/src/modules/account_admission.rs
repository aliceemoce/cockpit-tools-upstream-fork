//! 账号池统一准入规则。
//!
//! 中转站/账号池不能靠实际使用来试错，因此自动选号必须证明：认证有效、
//! 额度查询成功、快照新鲜、额度为正或平台权威无限额度。用户手动选号不走本规则。

/// 与 `codex_local_access_foundation::BOUND_OAUTH_QUOTA_RESERVE_MAX_SNAPSHOT_AGE_SECONDS` 同口径。
pub const MAX_SNAPSHOT_AGE_SECONDS: i64 = 3 * 60;

pub const REASON_QUOTA_UNKNOWN: &str = "quota-unknown";
pub const REASON_QUERY_FAILED: &str = "query-failed";
pub const REASON_QUOTA_STALE: &str = "quota-stale";
pub const REASON_QUOTA_EXHAUSTED: &str = "quota-exhausted";
pub const REASON_AUTH_INVALID: &str = "auth-invalid";
pub const REASON_DISABLED: &str = "disabled";
pub const REASON_COOLDOWN: &str = "cooldown";
pub const REASON_SCHEDULER_UNAVAILABLE: &str = "scheduler-unavailable";
pub const REASON_NOT_APPLICABLE: &str = "not_applicable";
pub const REASON_OK: &str = "ok";

pub fn normalize_timestamp(raw: i64) -> i64 {
    if raw <= 0 {
        return 0;
    }
    if raw > 10_000_000_000 {
        raw / 1000
    } else {
        raw
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AdmissionInput {
    pub auth_valid: bool,
    pub disabled: bool,
    pub cooldown_active: bool,
    pub scheduler_available: bool,
    pub quota_query_ok: bool,
    pub query_failed: bool,
    pub quota_known: bool,
    pub remaining_positive: bool,
    pub authoritative_unlimited: bool,
    pub queried_at: Option<i64>,
}

impl Default for AdmissionInput {
    fn default() -> Self {
        Self {
            auth_valid: true,
            disabled: false,
            cooldown_active: false,
            scheduler_available: true,
            quota_query_ok: false,
            query_failed: false,
            quota_known: false,
            remaining_positive: false,
            authoritative_unlimited: false,
            queried_at: None,
        }
    }
}

impl AdmissionInput {
    pub fn finite_remaining(remaining: f64) -> Self {
        Self {
            quota_query_ok: true,
            quota_known: true,
            remaining_positive: remaining.is_finite() && remaining > 0.0,
            queried_at: Some(chrono::Utc::now().timestamp()),
            ..Self::default()
        }
    }

    pub fn authoritative_unlimited() -> Self {
        Self {
            quota_query_ok: true,
            quota_known: true,
            authoritative_unlimited: true,
            queried_at: Some(chrono::Utc::now().timestamp()),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmissionDecision {
    pub admitted: bool,
    pub reason: &'static str,
    pub quota_query_status: &'static str,
    pub quota_status: &'static str,
    pub snapshot_age_seconds: Option<i64>,
}

pub fn evaluate(input: AdmissionInput, now: i64) -> AdmissionDecision {
    let mut decision = AdmissionDecision {
        admitted: false,
        reason: REASON_QUOTA_UNKNOWN,
        quota_query_status: if input.quota_query_ok {
            "ok"
        } else {
            "unknown"
        },
        quota_status: if input.quota_known {
            if input.remaining_positive || input.authoritative_unlimited {
                "positive"
            } else {
                "exhausted"
            }
        } else {
            "unknown"
        },
        snapshot_age_seconds: input.queried_at.map(|raw| {
            let queried_at = normalize_timestamp(raw);
            (now.saturating_sub(queried_at)).max(0)
        }),
    };

    if input.disabled {
        decision.reason = REASON_DISABLED;
        return decision;
    }
    if !input.auth_valid {
        decision.reason = REASON_AUTH_INVALID;
        return decision;
    }
    if input.cooldown_active {
        decision.reason = REASON_COOLDOWN;
        return decision;
    }
    if !input.scheduler_available {
        decision.reason = REASON_SCHEDULER_UNAVAILABLE;
        return decision;
    }
    if input.query_failed {
        decision.quota_query_status = "failed";
        decision.reason = REASON_QUERY_FAILED;
        return decision;
    }
    if !input.quota_query_ok {
        decision.reason = REASON_QUOTA_UNKNOWN;
        return decision;
    }
    let age = decision.snapshot_age_seconds.unwrap_or(i64::MAX);
    if age > MAX_SNAPSHOT_AGE_SECONDS {
        decision.reason = REASON_QUOTA_STALE;
        return decision;
    }
    if !input.quota_known {
        decision.reason = REASON_QUOTA_UNKNOWN;
        return decision;
    }
    if !input.remaining_positive && !input.authoritative_unlimited {
        decision.reason = REASON_QUOTA_EXHAUSTED;
        return decision;
    }

    decision.admitted = true;
    decision.reason = REASON_OK;
    decision
}

pub fn is_admitted(input: AdmissionInput, now: i64) -> bool {
    evaluate(input, now).admitted
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    #[test]
    fn unknown_quota_is_rejected() {
        let decision = evaluate(AdmissionInput::default(), NOW);
        assert!(!decision.admitted);
        assert_eq!(decision.reason, REASON_QUOTA_UNKNOWN);
    }

    #[test]
    fn query_failure_is_rejected_as_query_failed() {
        let decision = evaluate(
            AdmissionInput {
                query_failed: true,
                ..AdmissionInput::default()
            },
            NOW,
        );
        assert_eq!(decision.reason, REASON_QUERY_FAILED);
        assert_eq!(decision.quota_query_status, "failed");
    }

    #[test]
    fn stale_snapshot_is_rejected() {
        let decision = evaluate(
            AdmissionInput {
                quota_query_ok: true,
                quota_known: true,
                remaining_positive: true,
                queried_at: Some(NOW - MAX_SNAPSHOT_AGE_SECONDS - 1),
                ..AdmissionInput::default()
            },
            NOW,
        );
        assert_eq!(decision.reason, REASON_QUOTA_STALE);
    }

    #[test]
    fn exhausted_quota_is_rejected() {
        let decision = evaluate(
            AdmissionInput {
                quota_query_ok: true,
                quota_known: true,
                queried_at: Some(NOW),
                ..AdmissionInput::default()
            },
            NOW,
        );
        assert_eq!(decision.reason, REASON_QUOTA_EXHAUSTED);
    }

    #[test]
    fn finite_and_authoritative_unlimited_are_admitted() {
        let finite = evaluate(AdmissionInput::finite_remaining(12.0), NOW);
        assert!(finite.admitted);
        assert_eq!(finite.reason, REASON_OK);

        let unlimited = evaluate(AdmissionInput::authoritative_unlimited(), NOW);
        assert!(unlimited.admitted);
        assert_eq!(unlimited.quota_status, "positive");
    }

    #[test]
    fn hard_gates_are_rejected_with_fixed_reasons() {
        let cases = [
            (
                AdmissionInput {
                    disabled: true,
                    ..AdmissionInput::finite_remaining(10.0)
                },
                REASON_DISABLED,
            ),
            (
                AdmissionInput {
                    auth_valid: false,
                    ..AdmissionInput::finite_remaining(10.0)
                },
                REASON_AUTH_INVALID,
            ),
            (
                AdmissionInput {
                    cooldown_active: true,
                    ..AdmissionInput::finite_remaining(10.0)
                },
                REASON_COOLDOWN,
            ),
            (
                AdmissionInput {
                    scheduler_available: false,
                    ..AdmissionInput::finite_remaining(10.0)
                },
                REASON_SCHEDULER_UNAVAILABLE,
            ),
        ];
        for (input, reason) in cases {
            let decision = evaluate(input, NOW);
            assert!(!decision.admitted);
            assert_eq!(decision.reason, reason);
        }
    }

    #[test]
    fn millisecond_and_second_timestamps_are_normalized() {
        assert_eq!(normalize_timestamp(NOW * 1000), NOW);
        assert_eq!(normalize_timestamp(NOW), NOW);
        assert_eq!(normalize_timestamp(0), 0);
    }
}
