// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include <QAction>
#include <QPainterPath>
#include <QEvent>
#include <QLineEdit>
#include <QPainter>
#include <QCoreApplication>

namespace TeleMatrix {
class SecretFieldGuard final : public QObject {
public:
    explicit SecretFieldGuard(QLineEdit *field)
    : QObject(field), _field(field), _toggle(field->addAction(QIcon(), QLineEdit::TrailingPosition)) {
        field->setInputMethodHints(Qt::ImhSensitiveData | Qt::ImhNoPredictiveText | Qt::ImhNoAutoUppercase);
        field->setDragEnabled(false);
        field->installEventFilter(this);
        reveal(false);
        connect(_toggle, &QAction::triggered, this, [this] {
            reveal(_field->echoMode() == QLineEdit::Password);
        });
    }
private:
    bool eventFilter(QObject *, QEvent *event) override {
        if ((event->type() == QEvent::Hide || event->type() == QEvent::WindowDeactivate
                || event->type() == QEvent::EnabledChange || event->type() == QEvent::FocusOut)
            && _field->echoMode() == QLineEdit::Normal) {
            reveal(false);
        }
        return false;
    }
    void reveal(bool visible) {
        _field->setEchoMode(visible ? QLineEdit::Normal : QLineEdit::Password);
        _toggle->setText(visible ? QCoreApplication::translate("SecretField", "Hide")
                                 : QCoreApplication::translate("SecretField", "Show"));
        QPixmap icon(48, 48);
        icon.fill(Qt::transparent);
        QPainter p(&icon);
        p.setRenderHint(QPainter::Antialiasing);
        p.setPen(QPen(_field->palette().color(QPalette::Text), 3, Qt::SolidLine, Qt::RoundCap));
        QPainterPath eye;
        eye.moveTo(3,24);
        eye.quadTo(24,-3,45,24);
        eye.quadTo(24,51,3,24);
        p.drawPath(eye);
        p.drawEllipse(QPoint(24,24),6,6);
        if (visible) p.drawLine(6,6,42,42);
        p.end();
        _toggle->setIcon(QIcon(icon));
    }
    QLineEdit *_field;
    QAction *_toggle;
};
} // namespace TeleMatrix
