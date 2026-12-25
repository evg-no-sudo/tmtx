// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "../protocol/protocol_types.h"
#include <QDateTime>

namespace TeleMatrix::RoomSetup {

inline ServiceKind kind(const TimelineItem &item) {
    const auto service = std::get_if<TimelineServiceContent>(&item.content);
    return service ? service->kind : ServiceKind::Other;
}

inline bool access(ServiceKind k) {
    return k == ServiceKind::Permissions || k == ServiceKind::JoinRules
        || k == ServiceKind::GuestAccess || k == ServiceKind::HistoryVisibility;
}

inline bool security(const TimelineItem &item) {
    const auto k = kind(item);
    return access(k) || k == ServiceKind::Encryption || k == ServiceKind::Security;
}

struct Group {
    int end = 0;
    int ordinaryCount = 0;
    int accessRow = -1;

    bool hidden(int index, const TimelineItem &item) const {
        if (index >= end || index == accessRow) return false;
        return !security(item) || (accessRow >= 0 && access(kind(item)));
    }
};

// No synthetic events in the SDK slice. Stop at the first conversation,
// moderation action, unknown record, repeated setting or change of creator.
inline Group detect(const QVector<TimelineItem> &items, const QString &unread = {}) {
    if (items.isEmpty() || items.front().eventId.isEmpty()
        || kind(items.front()) != ServiceKind::Create) return {};
    const auto &first = items.front();
    if (first.sender.id.isEmpty() || first.timestamp <= 0 || first.delivery.deleted) return {};
    const auto date = QDateTime::fromSecsSinceEpoch(first.timestamp).date();
    Group result;
    unsigned seen = 0;
    int accessCount = 0;
    int firstAccess = -1;
    for (int i = 0; i < items.size() && i < 64; ++i) {
        const auto &item = items[i];
        const auto k = kind(item);
        if (item.delivery.deleted || item.isPinned || item.timestamp < first.timestamp
            || item.timestamp - first.timestamp > 60
            || QDateTime::fromSecsSinceEpoch(item.timestamp).date() != date
            || (!unread.isEmpty() && item.eventId == unread)
            || item.sender.id != first.sender.id) break;
        switch (k) {
        case ServiceKind::Create:
        case ServiceKind::Joined:
        case ServiceKind::Invited:
        case ServiceKind::Name:
        case ServiceKind::Topic:
        case ServiceKind::Alias:
        case ServiceKind::Avatar:
        case ServiceKind::Permissions:
        case ServiceKind::JoinRules:
        case ServiceKind::GuestAccess:
        case ServiceKind::HistoryVisibility:
        case ServiceKind::Encryption:
            break;
        default: return result.ordinaryCount > 1 ? result : Group{};
        }
        const auto bit = 1u << unsigned(k);
        if (k != ServiceKind::Invited && (seen & bit)) break;
        seen |= bit;
        if (access(k)) {
            if (++accessCount == 1) firstAccess = i;
            // Keep a visible summary only for the complete, familiar quartet.
            if (accessCount == 4) result.accessRow = firstAccess;
        } else if (k != ServiceKind::Encryption) {
            ++result.ordinaryCount;
        }
        result.end = i + 1;
    }
    return result.ordinaryCount > 1 ? result : Group{};
}

} // namespace TeleMatrix::RoomSetup
