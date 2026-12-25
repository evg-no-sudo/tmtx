// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include <QCoreApplication>
#include <QFile>

namespace TeleMatrix::Core {
inline bool archInstall() {
#ifdef Q_OS_LINUX
    return QCoreApplication::instance()
        && QCoreApplication::applicationFilePath() == QStringLiteral("/opt/tmtx/TMTX");
#else
    return false;
#endif
}

inline QString archVersion() {
    QFile file(QStringLiteral("/usr/lib/tmtx/version"));
    return file.open(QIODevice::ReadOnly) ? QString::fromLatin1(file.read(80)).trimmed() : QString();
}
} // namespace TeleMatrix::Core
