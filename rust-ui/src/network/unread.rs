// SPDX-License-Identifier: GPL-3.0-or-later
//! Homeservers can count every encrypted envelope, including ICE candidates.
//! Keep the server's count for unseen history, but exclude known call signals.
//! SDK message counts alone lose older unread messages on a limited sync or
//! when our own outgoing call signal is treated as an implicit read receipt.

use std::collections::VecDeque;

pub(super) fn call_signal(ty: &str) -> bool {
    ty.starts_with("m.call.")
        || matches!(
            ty,
            "org.matrix.msc4075.rtc.notification"
                | "org.matrix.msc4075.call.notify"
                | "org.matrix.msc4310.rtc.decline"
                | "org.matrix.msc4143.rtc.member"
                | "m.rtc.notification"
                | "m.rtc.member"
                | "m.rtc.decline"
                | "io.element.call.reaction"
        )
}

#[derive(Default)]
pub(super) struct Unread {
    server: u64,
    // Positions from the newest notification, oldest first. No message content.
    signals: VecDeque<u64>,
}

impl Unread {
    pub(super) fn update(&mut self, server: u64, incoming: &[bool], limited: bool) -> u64 {
        if limited || server == 0 {
            *self = Self::default();
        }
        let added = server.saturating_sub(self.server);
        self.server = server;
        // A receipt on another device can arrive together with new messages.
        // Never let an older signal displace an actual new unread message.
        let messages = incoming.iter().filter(|&&signal| !signal).count() as u64;
        let shift = added.max(messages.min(server));
        for offset in &mut self.signals {
            *offset = offset.saturating_add(shift);
        }
        while self.signals.front().is_some_and(|&offset| offset >= server) {
            self.signals.pop_front();
        }
        // Some servers already exclude signalling. Only discount the part
        // of a positive delta that cannot be explained by messages.
        let mut budget = added.saturating_sub(messages);
        for (index, &signal) in incoming.iter().enumerate() {
            if signal && budget > 0 {
                let offset = (incoming.len() - 1 - index) as u64;
                if offset < shift {
                    self.signals.push_back(offset);
                    budget -= 1;
                }
            }
        }
        while self.signals.len() > 1024 {
            self.signals.pop_front();
        }
        server.saturating_sub(self.signals.len() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CALL: bool = true;
    const TEXT: bool = false;

    #[test]
    fn encrypted_calls_preserve_unread_text_across_syncs() {
        let mut count = Unread::default();
        assert_eq!(count.update(1, &[TEXT], true), 1);
        assert_eq!(count.update(3, &[CALL, CALL], false), 1);
        assert_eq!(count.update(3, &[], false), 1);
        assert_eq!(count.update(5, &[TEXT, CALL], false), 2);
        assert_eq!(count.update(2, &[], false), 1);
        assert_eq!(count.update(1, &[], false), 0);
        assert_eq!(count.update(1, &[TEXT], false), 1);
        assert_eq!(count.update(0, &[], false), 0);
        assert_eq!(count.update(1, &[CALL], false), 0);
    }

    #[test]
    fn preserve_unknown_history_and_respect_server_filtering() {
        let mut count = Unread::default();
        assert_eq!(count.update(200, &[TEXT, CALL, CALL], true), 198);
        assert_eq!(count.update(200, &[CALL], false), 198);
        assert_eq!(count.update(201, &[CALL, TEXT], false), 199);
        assert_eq!(count.update(0, &[CALL], false), 0);
        assert_eq!(count.update(1, &[TEXT, CALL], false), 1);
        assert_eq!(count.update(10, &[CALL], true), 9);
        assert!(call_signal("m.call.candidates"));
        assert!(call_signal("org.matrix.msc4075.rtc.notification"));
        assert!(!call_signal("m.room.message"));
        assert!(!call_signal("m.room.encrypted"));
    }
}
