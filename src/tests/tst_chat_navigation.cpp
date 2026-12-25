// SPDX-License-Identifier: GPL-3.0-or-later
#include <QtTest>
#include "dialogs/chat_navigation.h"

using namespace TeleMatrix;
class TestChatNavigation : public QObject {
    Q_OBJECT
private slots:
    void emptyList() {
        for (auto jump : { ChatJump::First, ChatJump::Last, ChatJump::Next, ChatJump::Previous })
            QCOMPARE(chatJumpIndex(jump, -1, 0), -1);
    }
    void boundaries() {
        QCOMPARE(chatJumpIndex(ChatJump::Next, -1, 4), 0);
        QCOMPARE(chatJumpIndex(ChatJump::Previous, -1, 4), -1);
        QCOMPARE(chatJumpIndex(ChatJump::Previous, 0, 4), -1);
        QCOMPARE(chatJumpIndex(ChatJump::Next, 3, 4), -1);
        QCOMPARE(chatJumpIndex(ChatJump::Previous, 4, 3), -1);
    }
    void navigation() {
        QCOMPARE(chatJumpIndex(ChatJump::Next, 1, 4), 2);
        QCOMPARE(chatJumpIndex(ChatJump::Previous, 2, 4), 1);
        QCOMPARE(chatJumpIndex(ChatJump::First, 2, 4), 0);
        QCOMPARE(chatJumpIndex(ChatJump::Last, 2, 4), 3);
    }
};
QTEST_GUILESS_MAIN(TestChatNavigation)
#include "tst_chat_navigation.moc"
