// SPDX-License-Identifier: GPL-3.0-or-later
#include <QtTest>
#include "ui/widgets/visible_animation_timer.h"

class TestVisibleAnimationTimer : public QObject {
    Q_OBJECT
private slots:
    void pausesAndResumesOnlyRequestedAnimation() {
        QWidget window;
        QWidget child(&window);
        Ui::VisibleAnimationTimer timer(&child);
        timer.setRunning(true);
        QVERIFY(!timer.isActive());
        window.show();
        QVERIFY(timer.isActive());
        window.hide();
        QVERIFY(!timer.isActive());
        window.show();
        QVERIFY(timer.isActive());
        child.hide();
        QVERIFY(!timer.isActive());
        timer.setRunning(false);
        child.show();
        QVERIFY(!timer.isActive());
    }
};
QTEST_MAIN(TestVisibleAnimationTimer)
#include "tst_visible_animation_timer.moc"
