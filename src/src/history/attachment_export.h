// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QRegularExpression>
#include <QSaveFile>
#include <QTemporaryFile>

namespace TeleMatrix::AttachmentExport {

inline QString suggestedName(QString name) {
    static const QRegularExpression unsafe(
        QStringLiteral("[\\p{C}/\\\\:*?\"<>|]"));
    name = name.trimmed();
    return name.startsWith('.') || name.endsWith('.') || name.contains(unsafe)
        ? QString() : name;
}

inline bool copyContents(QFile &source, QFileDevice &output) {
    QByteArray buffer(65536, Qt::Uninitialized);
    qint64 total = 0;
    for (;;) {
        const auto n = source.read(buffer.data(), buffer.size());
        if (n < 0) return false;
        if (!n) return total == source.size() && output.flush();
        if (output.write(buffer.constData(), n) != n) return false;
        total += n;
    }
}

// Only for a destination explicitly confirmed in the native save dialog.
inline bool saveAs(const QString &path, const QString &target) {
    QFile source(path);
    QSaveFile output(target);
    return source.open(QIODevice::ReadOnly) && output.open(QIODevice::WriteOnly)
        && copyContents(source, output) && output.commit();
}

// Never open or replace a pre-existing download, even if its size matches.
inline QString prepareOpen(const QString &path, const QString &dir, const QString &name) {
    if (!QDir::isAbsolutePath(dir) || !QFileInfo(dir).isDir()) return {};
    const QFileInfo info(suggestedName(name));
    const auto suffix = info.suffix();
    static const QRegularExpression extension(QStringLiteral("^[a-zA-Z0-9]{1,16}$"));
    const auto base = info.completeBaseName().left(48);
    const auto pattern = (base.isEmpty() ? QStringLiteral("attachment") : base)
        + QStringLiteral("-XXXXXX.")
        + (extension.match(suffix).hasMatch() ? suffix : QStringLiteral("bin"));
    QFile source(path);
    QTemporaryFile output(QDir(dir).filePath(pattern));
    if (!source.open(QIODevice::ReadOnly) || !output.open()
        || !copyContents(source, output)) return {};
    const auto result = output.fileName();
    output.close();
    if (output.error() != QFileDevice::NoError) return {};
    output.setAutoRemove(false);
    return result;
}
} // namespace TeleMatrix::AttachmentExport
