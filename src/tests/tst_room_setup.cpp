// SPDX-License-Identifier: GPL-3.0-or-later
#include <QtTest>
#include "history/room_setup.h"

using namespace TeleMatrix;
using K = ServiceKind;
class TestRoomSetup : public QObject {
    Q_OBJECT
    static TimelineItem event(K k, int second = 0) {
        TimelineItem m;
        m.eventId = QString::number(int(k));
        m.sender.id = "@test:example.org";
        m.timestamp = 1750000000 + second;
        m.content = TimelineServiceContent{ .body = "translated", .kind = k };
        return m;
    }
private slots:
    void normalRoom() {
        QVector<TimelineItem> rows{event(K::Create), event(K::Joined), event(K::Permissions),
            event(K::JoinRules), event(K::GuestAccess), event(K::Encryption),
            event(K::HistoryVisibility), event(K::Name), event(K::Invited)};
        const auto group = RoomSetup::detect(rows);
        QCOMPARE(group.end, 9);
        QCOMPARE(group.ordinaryCount, 4);
        QCOMPARE(group.accessRow, 2);
        QVERIFY(!group.hidden(2, rows[2]));
        QVERIFY(!group.hidden(5, rows[5]));
        QVERIFY(group.hidden(7, rows[7]));
        for (auto k : {K::Encryption, K::Security, K::Permissions, K::GuestAccess,
                       K::HistoryVisibility, K::JoinRules}) QVERIFY(RoomSetup::security(event(k)));
    }
    void encryptionIsNeverFolded() {
        const QVector<TimelineItem> rows{event(K::Create), event(K::Joined), event(K::Encryption),
            event(K::Invited), event(K::Security), event(K::Name)};
        const auto group = RoomSetup::detect(rows);
        QCOMPARE(group.end, 4);
        QVERIFY(group.hidden(0, rows[0]));
        QVERIFY(!group.hidden(2, rows[2]));
        QVERIFY(!group.hidden(4, rows[4]));
        QVERIFY(!group.hidden(5, rows[5]));
    }
    void laterChangesStayVisible() {
        QVector<TimelineItem> rows{event(K::Create), event(K::Joined),
            event(K::Permissions), event(K::Permissions, 1), event(K::Name, 2)};
        auto group = RoomSetup::detect(rows);
        QCOMPARE(group.end, 3);
        QCOMPARE(group.accessRow, -1);
        for (int i = 2; i < rows.size(); ++i) QVERIFY(!group.hidden(i, rows[i]));
        rows[2] = event(K::Security);
        QCOMPARE(RoomSetup::detect(rows).end, 2);
        rows[2] = event(K::Other);
        QCOMPARE(RoomSetup::detect(rows).end, 2);
        rows[2] = event(K::Topic, 61);
        QCOMPARE(RoomSetup::detect(rows).end, 2);
        rows[2] = event(K::Name);
        rows[2].sender.id = "@another:example.org";
        QCOMPARE(RoomSetup::detect(rows).end, 2);
    }
    void neverFoldChatTextOrPartialHistory() {
        TimelineItem chat = event(K::Create);
        chat.content = TimelineTextContent{ .body = "test created the room" };
        QVERIFY(!RoomSetup::detect({chat, event(K::Joined)}).end);
        QVERIFY(!RoomSetup::detect({event(K::Joined), event(K::Name)}).end);
        QVERIFY(!RoomSetup::detect({event(K::Create)}).end);
        const QVector<TimelineItem> rows{event(K::Create), event(K::Joined), chat, event(K::Name)};
        QCOMPARE(RoomSetup::detect(rows).end, 2);
    }
    void stopAtUnreadOrPinned() {
        auto join = event(K::Joined);
        join.eventId = "$join";
        QVERIFY(!RoomSetup::detect({event(K::Create), join}, join.eventId).end);
        join.isPinned = true;
        QVERIFY(!RoomSetup::detect({event(K::Create), join}).end);
    }
};
QTEST_GUILESS_MAIN(TestRoomSetup)
#include "tst_room_setup.moc"
