use std::time::Duration;

pub const IDLE_DELAY: Duration = Duration::from_secs(3);

pub fn inhibit_idle(attached: bool, started: bool, paused: bool, blocked: bool) -> bool {
    attached && started && !paused && !blocked
}

#[derive(Debug, PartialEq)]
pub enum Feedback {
    None,
    Loading,
    Error,
}

#[derive(Default)]
pub struct Visibility {
    pub paused: bool,
    pub busy: bool,
    pub blocked: bool,
    pub preparing: bool,
    pub scrubbing: bool,
    pub menu: bool,
}

impl Visibility {
    pub fn feedback(&self, buffering: bool) -> Feedback {
        if self.busy {
            Feedback::Loading
        } else if self.blocked {
            Feedback::Error
        } else if self.preparing || (buffering && !self.paused) {
            Feedback::Loading
        } else {
            Feedback::None
        }
    }

    pub fn show(&self, idle: Duration) -> bool {
        self.paused
            || self.busy
            || self.blocked
            || self.preparing
            || self.scrubbing
            || self.menu
            || idle < IDLE_DELAY
    }

    pub fn show_with_focus(
        &self,
        idle: Duration,
        control_focused: bool,
        focus_stage: impl FnOnce() -> bool,
    ) -> bool {
        self.show(idle) || (control_focused && !focus_stage())
    }
}

#[derive(Debug, PartialEq)]
pub enum Escape {
    Menu,
    Fullscreen,
    Exit,
}

pub fn escape(menu: bool, fullscreen: bool) -> Escape {
    if menu {
        Escape::Menu
    } else if fullscreen {
        Escape::Fullscreen
    } else {
        Escape::Exit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_active_playback_inhibits_idle_sleep() {
        assert!(inhibit_idle(true, true, false, false));
        assert!(!inhibit_idle(false, true, false, false));
        assert!(!inhibit_idle(true, false, false, false));
        assert!(!inhibit_idle(true, true, true, false));
        assert!(!inhibit_idle(true, true, false, true));
    }

    #[test]
    fn remote_focus_expires_only_after_a_safe_handoff_to_the_stage() {
        let mut state = Visibility::default();
        assert!(state.show_with_focus(Duration::ZERO, true, || panic!()));
        assert!(!state.show_with_focus(IDLE_DELAY, true, || true));
        assert!(state.show_with_focus(IDLE_DELAY, true, || false));
        assert!(!state.show_with_focus(IDLE_DELAY, false, || panic!()));
        state.menu = true;
        assert!(state.show_with_focus(IDLE_DELAY, true, || panic!()));
    }

    #[test]
    fn loading_replaces_errors_only_during_a_retry() {
        let mut state = Visibility {
            preparing: true,
            blocked: true,
            busy: true,
            ..Default::default()
        };
        assert_eq!(state.feedback(false), Feedback::Loading);
        state.busy = false;
        assert_eq!(state.feedback(true), Feedback::Error);
        state.blocked = false;
        assert_eq!(state.feedback(false), Feedback::Loading);
        state.preparing = false;
        assert_eq!(state.feedback(false), Feedback::None);
        assert_eq!(state.feedback(true), Feedback::Loading);
        state.paused = true;
        assert_eq!(state.feedback(true), Feedback::None);
    }

    #[test]
    fn playing_idle_hides_at_three_seconds() {
        let state = Visibility::default();
        assert!(state.show(Duration::from_millis(2999)));
        assert!(!state.show(IDLE_DELAY));
        assert!(state.show(Duration::ZERO));
    }

    #[test]
    fn each_interaction_or_nonplaying_state_keeps_controls_visible() {
        for state in [
            Visibility {
                paused: true,
                ..Default::default()
            },
            Visibility {
                busy: true,
                ..Default::default()
            },
            Visibility {
                blocked: true,
                ..Default::default()
            },
            Visibility {
                preparing: true,
                ..Default::default()
            },
            Visibility {
                scrubbing: true,
                ..Default::default()
            },
            Visibility {
                menu: true,
                ..Default::default()
            },
        ] {
            assert!(state.show(Duration::from_secs(100)));
        }
    }

    #[test]
    fn escape_dismisses_menu_before_fullscreen_before_exit() {
        assert_eq!(escape(true, true), Escape::Menu);
        assert_eq!(escape(true, false), Escape::Menu);
        assert_eq!(escape(false, true), Escape::Fullscreen);
        assert_eq!(escape(false, false), Escape::Exit);
    }

    #[test]
    fn chrome_is_unmeasured_and_media_identity_does_not_depend_on_visibility() {
        let source = include_str!("playback.rs");
        assert_eq!(
            source
                .matches("stage.set_child(Some(&video_size.0))")
                .count(),
            1
        );
        assert_eq!(source.matches("viewport.add_overlay(video)").count(), 1);
        assert!(source.contains("viewport.set_clip_overlay(video, true)"));
        assert!(source.contains("stage.add_overlay(&media.captions)"));
        for overlay in ["header", "footer", "feedback"] {
            assert!(source.contains(&format!("stage.set_measure_overlay(&{overlay}, false)")));
        }
        let presentation = source
            .split("fn refresh_presentation(&self)")
            .nth(1)
            .unwrap()
            .split("fn seek_relative")
            .next()
            .unwrap();
        for forbidden in [
            "pipeline",
            "attach(",
            "detach(",
            "Command::",
            "set_content(",
        ] {
            assert!(!presentation.contains(forbidden));
        }
        assert!(presentation.contains("chrome.set_can_target(visible)"));
        assert!(presentation.contains("chrome.set_sensitive(visible)"));
    }

    #[test]
    fn teardown_removes_both_timer_sources_before_media_detach() {
        let source = include_str!("playback.rs");
        let close = source.split("pub fn close(&self").nth(1).unwrap();
        let detach = close.find("self.detach()").unwrap();
        for timer in ["presentation_timer", "tick_timer"] {
            assert!(close.find(timer).unwrap() < detach);
        }
        assert!(close[..detach].contains("timer.remove()"));
        let unload = source.split("fn detach(&self)").nth(1).unwrap();
        assert!(
            unload.find("self.keep_awake(false)").unwrap()
                < unload.find("self.media().unload()").unwrap()
        );
    }
}
