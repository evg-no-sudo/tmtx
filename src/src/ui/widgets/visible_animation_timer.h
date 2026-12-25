// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include <QEvent>
#include <QTimer>
#include <QWidget>

namespace Ui {

// Visual ticks only. A hidden widget must not stop protocol timers or retries.
class VisibleAnimationTimer final : public QTimer {
public:
    explicit VisibleAnimationTimer(QWidget *widget)
        : QTimer(widget), _shown(widget->isVisible() && !widget->window()->isMinimized()) {
        widget->installEventFilter(this);
        setInterval(33);
    }
    void setRunning(bool running) {
        _requested = running;
        sync();
    }
protected:
    bool eventFilter(QObject *, QEvent *event) override {
        if (event->type() == QEvent::Hide || event->type() == QEvent::Show) {
            _shown = event->type() == QEvent::Show;
            sync();
        }
        return false;
    }
private:
    void sync() {
        if (_requested && _shown) {
            if (!isActive()) start();
        } else {
            stop();
        }
    }
    bool _shown;
    bool _requested = false;
};

} // namespace Ui
