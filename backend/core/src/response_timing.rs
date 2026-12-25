//! Offline application-response wait policy for one correlated responder.
//! Durations are provided by a verified service/profile; no universal defaults.
//! This is not a serial driver, ISO-TP frame timer or functional CAN ECU collector.

use std::time::Duration;

/// Select an explicitly verified application profile, not an adapter version.
/// The CVN variants cover the historical ISO 15031-5:2006 service 09/06 case.
/// Generic classic profiles intentionally do not extend on NRC 78.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitProfile {
    Iso9141Obd,
    J1850Obd,
    KwpObd,
    CanObd,
    KwpCvn,
    CanCvn,
    UdsPhysical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WaitError {
    #[error("Invalid application response timing budget")]
    InvalidBudget,
    #[error("Response timestamp precedes the previous observation")]
    NonMonotonic,
    #[error("Application response wait expired")]
    Expired,
    #[error("Pending response is not permitted by this timing profile")]
    PendingNotAllowed,
    #[error("Application response wait is closed")]
    Closed,
}

/// Only supply events already correlated to the same request and responder.
/// FinalStarted is not completion: multi-frame transport still must validate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseEvent {
    Pending,
    FinalStarted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitOutcome {
    Waiting(Duration),
    FinalStarted { remaining_total: Duration },
}

#[derive(Debug)]
pub struct ResponseWait {
    pending_window: Option<Duration>,
    absolute: Duration,
    deadline: Duration,
    last: Duration,
    closed: bool,
}

impl ResponseWait {
    /// All durations are elapsed from confirmed request transmission.
    /// The caller also owns the full transaction deadline (including send),
    /// transport frame deadlines and any separate P3 inter-request interval.
    /// For KWP CVN, pending reloads initial P2; CAN CVN and UDS require an
    /// explicit enhanced window. No pending window is inferred for generic OBD.
    pub fn new(
        profile: WaitProfile,
        initial: Duration,
        enhanced: Option<Duration>,
        absolute: Duration,
    ) -> Result<Self, WaitError> {
        if initial.is_zero() || absolute < initial {
            return Err(WaitError::InvalidBudget);
        }
        let pending_window = match (profile, enhanced) {
            (WaitProfile::KwpCvn, None) => Some(initial),
            (WaitProfile::CanCvn | WaitProfile::UdsPhysical, Some(window)) if !window.is_zero() => {
                Some(window)
            }
            (
                WaitProfile::Iso9141Obd
                | WaitProfile::J1850Obd
                | WaitProfile::KwpObd
                | WaitProfile::CanObd,
                None,
            ) => None,
            _ => return Err(WaitError::InvalidBudget),
        };
        Ok(Self {
            pending_window,
            absolute,
            deadline: initial,
            last: Duration::ZERO,
            closed: false,
        })
    }

    /// Check the current application deadline without sending another request.
    /// At the deadline the window is expired; an expired wait cannot reopen.
    pub fn remaining(&mut self, elapsed: Duration) -> Result<Duration, WaitError> {
        if self.closed {
            return Err(WaitError::Closed);
        }
        let error = if elapsed < self.last {
            Some(WaitError::NonMonotonic)
        } else if elapsed >= self.deadline {
            Some(WaitError::Expired)
        } else {
            None
        };
        if let Some(error) = error {
            self.closed = true;
            return Err(error);
        }
        self.last = elapsed;
        Ok(self.deadline - elapsed)
    }

    /// A valid pending event reloads only the permitted application window.
    /// The absolute budget never moves, including after repeated pending events.
    pub fn observe(
        &mut self,
        elapsed: Duration,
        event: ResponseEvent,
    ) -> Result<WaitOutcome, WaitError> {
        self.remaining(elapsed)?;
        match event {
            ResponseEvent::Pending => {
                let Some(window) = self.pending_window else {
                    self.closed = true;
                    return Err(WaitError::PendingNotAllowed);
                };
                self.deadline = elapsed.saturating_add(window).min(self.absolute);
                Ok(WaitOutcome::Waiting(self.deadline - elapsed))
            }
            ResponseEvent::FinalStarted => {
                self.closed = true;
                Ok(WaitOutcome::FinalStarted {
                    remaining_total: self.absolute - elapsed,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn repeated_pending_never_extends_absolute_limit() {
        let mut wait =
            ResponseWait::new(WaitProfile::UdsPhysical, ms(100), Some(ms(500)), ms(1000)).unwrap();
        for elapsed in [90, 500] {
            assert_eq!(
                wait.observe(ms(elapsed), ResponseEvent::Pending),
                Ok(WaitOutcome::Waiting(ms(500)))
            );
        }
        assert_eq!(
            wait.observe(ms(990), ResponseEvent::Pending),
            Ok(WaitOutcome::Waiting(ms(10)))
        );
        assert_eq!(wait.remaining(ms(1000)), Err(WaitError::Expired));
        assert_eq!(
            wait.observe(ms(1001), ResponseEvent::Pending),
            Err(WaitError::Closed)
        );
    }

    #[test]
    fn kwp_and_can_cvn_reload_different_explicit_windows() {
        let mut kwp = ResponseWait::new(WaitProfile::KwpCvn, ms(100), None, ms(1000)).unwrap();
        let mut can =
            ResponseWait::new(WaitProfile::CanCvn, ms(100), Some(ms(500)), ms(1000)).unwrap();
        assert_eq!(
            kwp.observe(ms(90), ResponseEvent::Pending),
            Ok(WaitOutcome::Waiting(ms(100)))
        );
        assert_eq!(
            can.observe(ms(90), ResponseEvent::Pending),
            Ok(WaitOutcome::Waiting(ms(500)))
        );
        assert_eq!(kwp.remaining(ms(190)), Err(WaitError::Expired));
        assert_eq!(can.remaining(ms(190)), Ok(ms(400)));
    }

    #[test]
    fn generic_classic_profiles_do_not_accept_pending() {
        for profile in [
            WaitProfile::Iso9141Obd,
            WaitProfile::J1850Obd,
            WaitProfile::KwpObd,
            WaitProfile::CanObd,
        ] {
            let mut wait = ResponseWait::new(profile, ms(100), None, ms(1000)).unwrap();
            assert_eq!(
                wait.observe(ms(90), ResponseEvent::Pending),
                Err(WaitError::PendingNotAllowed)
            );
            assert_eq!(wait.remaining(ms(91)), Err(WaitError::Closed));
        }
    }

    #[test]
    fn final_start_is_not_transport_completion_and_closes_wait() {
        let mut wait =
            ResponseWait::new(WaitProfile::CanCvn, ms(100), Some(ms(500)), ms(1000)).unwrap();
        wait.observe(ms(90), ResponseEvent::Pending).unwrap();
        assert_eq!(
            wait.observe(ms(580), ResponseEvent::FinalStarted),
            Ok(WaitOutcome::FinalStarted {
                remaining_total: ms(420),
            })
        );
        assert_eq!(wait.remaining(ms(581)), Err(WaitError::Closed));
    }

    #[test]
    fn late_or_nonmonotonic_events_cannot_reopen_wait() {
        let mut wait = ResponseWait::new(WaitProfile::KwpCvn, ms(100), None, ms(1000)).unwrap();
        assert_eq!(wait.remaining(ms(90)), Ok(ms(10)));
        assert_eq!(
            wait.observe(ms(89), ResponseEvent::Pending),
            Err(WaitError::NonMonotonic)
        );
        assert_eq!(wait.remaining(ms(90)), Err(WaitError::Closed));
        let mut wait = ResponseWait::new(WaitProfile::KwpCvn, ms(100), None, ms(1000)).unwrap();
        assert_eq!(
            wait.observe(ms(100), ResponseEvent::Pending),
            Err(WaitError::Expired)
        );
    }

    #[test]
    fn enhanced_window_saturates_without_moving_the_absolute_deadline() {
        let tick = Duration::from_nanos(1);
        let mut wait = ResponseWait::new(
            WaitProfile::CanCvn,
            Duration::MAX,
            Some(Duration::MAX),
            Duration::MAX,
        )
        .unwrap();
        assert_eq!(
            wait.observe(Duration::MAX - tick, ResponseEvent::Pending),
            Ok(WaitOutcome::Waiting(tick))
        );
        assert_eq!(
            wait.observe(Duration::MAX, ResponseEvent::FinalStarted),
            Err(WaitError::Expired)
        );
        assert_eq!(wait.remaining(Duration::ZERO), Err(WaitError::Closed));
    }

    #[test]
    fn a_pending_responder_cannot_extend_another_responders_wait() {
        let new_wait =
            || ResponseWait::new(WaitProfile::CanCvn, ms(20), Some(ms(90)), ms(100)).unwrap();
        let mut first = new_wait();
        let mut second = new_wait();
        assert_eq!(
            first.observe(ms(15), ResponseEvent::Pending),
            Ok(WaitOutcome::Waiting(ms(85)))
        );
        assert_eq!(
            second.observe(ms(20), ResponseEvent::FinalStarted),
            Err(WaitError::Expired)
        );
        assert_eq!(
            first.observe(ms(99), ResponseEvent::FinalStarted),
            Ok(WaitOutcome::FinalStarted {
                remaining_total: ms(1)
            })
        );
        assert_eq!(
            first.observe(ms(99), ResponseEvent::Pending),
            Err(WaitError::Closed)
        );
    }

    #[test]
    fn invalid_budgets_are_rejected_without_inferred_defaults() {
        for (profile, initial, enhanced, absolute) in [
            (WaitProfile::CanCvn, ms(0), Some(ms(500)), ms(1000)),
            (WaitProfile::CanCvn, ms(100), None, ms(1000)),
            (WaitProfile::UdsPhysical, ms(100), Some(ms(0)), ms(1000)),
            (WaitProfile::KwpCvn, ms(100), Some(ms(500)), ms(1000)),
            (WaitProfile::CanObd, ms(100), Some(ms(500)), ms(1000)),
            (WaitProfile::KwpObd, ms(100), None, ms(50)),
        ] {
            assert!(matches!(
                ResponseWait::new(profile, initial, enhanced, absolute),
                Err(WaitError::InvalidBudget)
            ));
        }
    }
}
