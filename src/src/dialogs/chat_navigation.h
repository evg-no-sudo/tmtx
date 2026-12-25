// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from Telegram Desktop, dialogs/dialogs_inner_widget.cpp.
// Copyright (c) The Telegram Desktop Authors.
#pragma once

namespace TeleMatrix {

enum class ChatJump { Previous, Next, First, Last };

// The caller supplies the visible Matrix room list, after folder filtering.
// No wraparound or implicit change of folder at either boundary.
constexpr int chatJumpIndex(ChatJump jump, int current, int count) {
    if (count <= 0) return -1;
    switch (jump) {
    case ChatJump::First: return 0;
    case ChatJump::Last: return count - 1;
    case ChatJump::Previous: return current > 0 && current < count ? current - 1 : -1;
    case ChatJump::Next: return current >= -1 && current < count - 1 ? current + 1 : -1;
    }
    return -1;
}

} // namespace TeleMatrix
