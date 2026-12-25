// SPDX-License-Identifier: GPL-3.0-or-later
#include <QtTest>
#include "history/attachment_export.h"

using namespace TeleMatrix::AttachmentExport;

class AttachmentExportTest : public QObject {
    Q_OBJECT
private slots:
    void collisionsAndTraversal() {
        QTemporaryDir directory;
        QVERIFY(directory.isValid());
        QFile source(directory.filePath("cached"));
        QVERIFY(source.open(QIODevice::WriteOnly));
        QCOMPARE(source.write("new"), 3);
        source.close();
        QFile existing(directory.filePath("report.pdf"));
        QVERIFY(existing.open(QIODevice::WriteOnly));
        QCOMPARE(existing.write("old"), 3);
        existing.close();
        for (auto name : { "report.pdf", "../report.pdf", "/tmp/report.pdf",
                           "..\\report.pdf", "hidden\n.pdf", "..", "" }) {
            const auto path = prepareOpen(source.fileName(), directory.path(), name);
            QVERIFY(!path.isEmpty());
            QCOMPARE(QFileInfo(path).absolutePath(), directory.path());
            QVERIFY(path != existing.fileName());
            QFile copy(path);
            QVERIFY(copy.open(QIODevice::ReadOnly));
            QCOMPARE(copy.readAll(), "new");
        }
        QVERIFY(existing.open(QIODevice::ReadOnly));
        QCOMPARE(existing.readAll(), "old");
        existing.close();
        QVERIFY(!saveAs(directory.filePath("missing"), existing.fileName()));
        QVERIFY(existing.open(QIODevice::ReadOnly));
        QCOMPARE(existing.readAll(), "old");
    }
    void rejectsUnsafeNames() {
        for (auto name : {"../x", "..\\x", "C:x", ".hidden", "/etc/passwd", "x\ny"})
            QVERIFY(suggestedName(name).isEmpty());
        QCOMPARE(suggestedName("отчёт.pdf"), QStringLiteral("отчёт.pdf"));
        QVERIFY(prepareOpen("missing", "/tmp", "x").isEmpty());
    }
};
QTEST_GUILESS_MAIN(AttachmentExportTest)
#include "tst_attachment_export.moc"
