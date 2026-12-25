// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include "protocol/protocol_types.h"

namespace TeleMatrix {
inline bool isProvisionalText(const TimelineItem &item) {
    return item.delivery.outgoing && isTextMessage(item)
        && item.delivery.sendState == SendState::Sending
        && item.transactionId.isEmpty() && item.eventId.startsWith("local-");
}

// A menu or editor can outlive a local echo. Never guess by text or position.
inline QString currentEditTarget(const QVector<TimelineItem> &items, const QString &id) {
    if (!id.isEmpty() && !id.startsWith('$')) {
        for (const auto &item : items) {
            if (item.delivery.outgoing && item.transactionId == id && item.eventId.startsWith('$')) {
                return item.eventId;
            }
        }
    }
    return id;
}
} // namespace TeleMatrix
