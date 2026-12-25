// SPDX-License-Identifier: GPL-3.0-or-later
#include "dialogs/dialogs_filter_sidebar.h"
#include "dialogs/dialogs_inner.h"
#include "history/history_list.h"
#include "ui/secret_field.h"
#include <QApplication>
#include <QMenu>
#include <QClipboard>
#include <QMimeData>
#include <QTimer>
#include <QBuffer>
#include <QShortcut>
#include "history/history_pending_local_media.h"
#include <QVBoxLayout>
#include "history/history_input.h"
#include "history/history_popup_menu_style.h"
#include "history/history_send_files_dialog.h"
#include "ui/widgets/formatted_text_edit.h"
#include <QMouseEvent>
#include <QTranslator>
#include <QDebug>
using namespace TeleMatrix;
#define CHECK(x) do { if (!(x)) qFatal("Failed: " #x); } while (false)
int main(int argc, char **argv) {
    QApplication app(argc, argv);
    app.setWindowIcon(QIcon(":/telematrix/app/icon.svg"));
    for (int size : {16, 22, 32, 64, 128}) {
        const auto image = app.windowIcon().pixmap(QSize(size, size), 1.0).toImage();
        CHECK(image.size() == QSize(size, size));
        CHECK(image.pixelColor(0, 0).alpha() == 0);
        const auto bg = image.pixelColor(size / 2, size / 6);
        CHECK(bg.alpha() == 255 && bg.green() > bg.red() && bg.blue() > bg.red());
        if (size == 64) {
            CHECK(image.pixelColor(18, 30) == QColor(Qt::white));
            CHECK(image.pixelColor(34, 34) == QColor("#adffeb"));
        }
    }
    qInfo() << "TMTX turquoise icon OK";
    QTranslator ru;
    CHECK(ru.load(":/translations/telematrix_ru.qm"));
    app.installTranslator(&ru);
    if (app.arguments().contains("--composer-probe")) {
        QWidget window;
        auto *layout = new QVBoxLayout(&window);
        auto *input = new HistoryInput(nullptr, &window);
        layout->addStretch();
        layout->addWidget(input);
        QObject::connect(input, &HistoryInput::attachmentsPasted, &window,
            [&](QStringList paths, QImage image) {
                auto files = image.isNull() ? prepareFiles(paths) : prepareClipboardImage(image);
                CHECK(!files.isEmpty());
                qInfo() << "Preview" << files.size() << image.size();
                HistorySendFilesDialog dialog(&window, files);
                dialog.exec();
            });
        new QShortcut(QKeySequence("Ctrl+1"), &window, [] {
            QImage image(120, 100, QImage::Format_ARGB32);
            image.fill(Qt::cyan);
            QApplication::clipboard()->setImage(image);
        });
        new QShortcut(QKeySequence("Ctrl+2"), &window, [] {
            auto *files = new QMimeData;
            files->setUrls({ QUrl::fromLocalFile("/tmp/файл.txt"),
                             QUrl::fromLocalFile("/tmp/second.txt") });
            QApplication::clipboard()->setMimeData(files);
        });
        window.resize(960, 660);
        window.show();
        QTimer::singleShot(30000, &app, &QApplication::quit);
        return app.exec();
    }
    {
        HistoryInput input(nullptr);
        input.resize(640, 54);
        input.move(25, 490);
        input.show();
        app.processEvents();
        auto *field = input.findChild<Ui::FormattedTextEdit *>();
        CHECK(field);
        QStringList paths;
        QImage pasted;
        int count = 0;
        QObject::connect(&input, &HistoryInput::attachmentsPasted,
            [&](QStringList files, QImage image) { paths = files; pasted = image; ++count; });
        auto *cb = QApplication::clipboard();
        cb->setText("черновик");
        field->paste();
        CHECK(field->toPlainText() == "черновик" && count == 0);
        QImage image(20, 15, QImage::Format_ARGB32);
        image.fill(Qt::red);
        cb->setImage(image);
        CHECK(field->canPaste());
        QKeyEvent paste(QEvent::KeyPress, Qt::Key_V, Qt::ControlModifier);
        QApplication::sendEvent(field, &paste);
        CHECK(count == 1 && pasted.size() == image.size());
        QString temp;
        {
            auto files = prepareClipboardImage(pasted);
            CHECK(files.size() == 1 && files.front().kind == PreparedFileKind::Image);
            temp = files.front().path;
            CHECK(QImage(temp).pixelColor(0,0) == QColor(Qt::red));
            HistorySendFilesDialog dialog(nullptr, files);
            QTimer::singleShot(0, &dialog, &QDialog::reject);
            CHECK(dialog.exec() == QDialog::Rejected);
        }
        CHECK(!QFile::exists(temp));
        QTemporaryDir dir;
        const auto a = dir.filePath("мой файл.txt"), b = dir.filePath("2.txt");
        for (auto path : {a, b}) {
            QFile f(path);
            CHECK(f.open(QIODevice::WriteOnly) && f.write("file") == 4);
        }
        auto *mime = new QMimeData;
        mime->setUrls({QUrl::fromLocalFile(a), QUrl::fromLocalFile(b)});
        mime->setText("ignored");
        cb->setMimeData(mime);
        const auto point = QPoint(195, 10);
        const auto click = field->viewport()->mapToGlobal(point);
        QContextMenuEvent right(QContextMenuEvent::Mouse, point, click);
        QApplication::sendEvent(field->viewport(), &right);
        app.processEvents();
        auto *popup = input.findChild<HistoryPopupMenuStyle::PopupMenu *>();
        CHECK(popup && popup->isVisible());
        CHECK(qAbs(popup->geometry().left() - click.x()) <= 24);
        CHECK(qAbs(popup->geometry().bottom() - click.y()) <= 24);
        for (auto *action : popup->actions()) {
            if (action->text() == "Вставить") {
                CHECK(action->isEnabled());
                action->trigger();
            }
        }
        popup->hideMenu();
        CHECK(count == 2 && paths == QStringList({a,b}));
        auto *gnome = new QMimeData;
        gnome->setData("x-special/gnome-copied-files", "cut\n" + QUrl::fromLocalFile(a).toEncoded());
        cb->setMimeData(gnome);
        CHECK(field->canPaste());
        field->paste();
        CHECK(count == 3 && paths == QStringList({a}) && QFile::exists(a));
        CHECK(field->toPlainText() == "черновик");
        auto *mixed = new QMimeData;
        mixed->setUrls({QUrl::fromLocalFile(a), QUrl("https://example.org/")});
        cb->setMimeData(mixed);
        field->paste();
        CHECK(count == 4 && paths.isEmpty() && pasted.isNull());
        QBuffer png;
        CHECK(png.open(QIODevice::WriteOnly) && image.save(&png, "PNG"));
        auto *bytes = new QMimeData;
        bytes->setData("image/png", png.data());
        cb->setMimeData(bytes);
        field->paste();
        CHECK(count == 5 && pasted.size() == image.size());
        HistoryPendingLocalMediaState pending;
        {
            auto files = prepareClipboardImage(pasted);
            HistorySendFilesDialog dialog(nullptr, files);
            QTimer::singleShot(0, &dialog, &QDialog::accept);
            CHECK(dialog.exec() == QDialog::Accepted);
            const auto &file = dialog.files().front();
            temp = file.path;
            pending.insert("upload", PendingLocalMediaUpload{
                .mediaPath = temp, .clipboardDir = file.clipboardDir});
        }
        CHECK(QFile::exists(temp));
        CHECK(pending.take("upload").has_value());
        CHECK(!QFile::exists(temp));
        CHECK(field->toPlainText() == "черновик");
        cb->clear();
        qInfo() << "Clipboard, preview, cancellation and menu placement OK";
    }
    DialogsFilterSidebar sidebar;
    sidebar.resize(sidebar.width(), 700);
    QVector<FolderInfo> filters;
    for (int id : {0, 1, kRoomsFilter, 2, kSpacesMenu}) {
        FolderInfo filter;
        filter.filterId = id;
        filters.push_back(filter);
    }
    for (auto id : {"!space1:example.org", "!space2:example.org"}) {
        FolderInfo space;
        space.isSpace = true;
        space.spaceId = id;
        space.displayName = id;
        filters.push_back(space);
    }
    sidebar.setFilters(filters);
    sidebar.show();
    app.processEvents();
    QString selection;
    QObject::connect(&sidebar, &DialogsFilterSidebar::spaceSelected,
        [&](QString id) { selection = id; });
    for (int choice : {1, 2, 0}) {
        QPointF p(25, 330);
        QMouseEvent press(QEvent::MouseButtonPress, p, p, Qt::LeftButton, Qt::LeftButton, {});
        QApplication::sendEvent(&sidebar, &press);
        auto *menu = qobject_cast<QMenu *>(QApplication::activePopupWidget());
        CHECK(menu && menu->actions().size() == 5);
        CHECK(menu->actions().first()->text() == "Все чаты");
        menu->actions()[choice]->trigger();
        menu->close();
        if (choice) CHECK(selection == filters[choice + 4].spaceId);
        CHECK(sidebar.activeSpaceId() == (choice ? selection : QString()));
    }
    sidebar.setActiveFilter(kRoomsFilter);
    CHECK(sidebar.activeFilterId() == kRoomsFilter);
    DialogsInner results;
    SearchPage page;
    SearchHit hit;
    hit.roomId = "!test:example.org";
    hit.eventId = "$deleted";
    page.hits.push_back(hit);
    page.totalApprox = 1;
    results.setSearchResults(page);
    results.appendSearchResults(page);
    CHECK(results.searchResultsCount() == 1);
    CHECK(results.searchResultTop(1) > results.searchResultTop(0));
    CHECK(results.selectNextSearchResult() == 0);
    TimelineSlice slice;
    TimelineItem item;
    item.eventId = hit.eventId;
    item.delivery.deleted = true;
    slice.items.push_back(item);
    results.hideRedactedHits("!other:example.org", slice);
    CHECK(results.searchResultsCount() == 1);
    results.hideRedactedHits(hit.roomId, slice);
    CHECK(results.searchResultsCount() == 0 && results.searchTotalApprox() == 0);
    results.setSearchResults(page);
    CHECK(results.searchResultsCount() == 0);
    results.appendSearchResults(page);
    CHECK(results.searchResultsCount() == 0);
    HistoryList history;
    history.setRoomId(hit.roomId);
    TimelineSlice messages;
    TimelineItem incoming, outgoing;
    incoming.eventId = "$incoming";
    outgoing.eventId = "$outgoing";
    outgoing.delivery.outgoing = true;
    messages.items = {incoming, outgoing};
    history.setSlice(messages);
    history.enterSelectionMode(0);
    CHECK(history.selectedEventIdsInOrder() == QStringList{"$incoming"});
    history.setRedactionPermissions(true, false);
    CHECK(history.deletableSelection().isEmpty());
    history.setRedactionPermissions(true, true);
    CHECK(history.deletableSelection() == QStringList{"$incoming"});
    history.setRedactionPermissions(true, false);
    CHECK(history.deletableSelection().isEmpty());
    history.exitSelectionMode();
    history.enterSelectionMode(1);
    CHECK(history.deletableSelection() == QStringList{"$outgoing"});
    history.setRoomId("!other:example.org");
    CHECK(history.deletableSelection().isEmpty());
    QLineEdit field;
    new SecretFieldGuard(&field);
    const auto sample = QString("  русский текст  ").repeated(8);
    field.show();
    field.insert(sample);
    CHECK(field.echoMode() == QLineEdit::Password);
    field.actions().first()->trigger();
    CHECK(field.displayText() == sample);
    field.hide();
    CHECK(field.echoMode() == QLineEdit::Password && field.text() == sample);
    qInfo() << "OK: redaction and stale search pages, two spaces, all chats, rooms, translation, secret mask, reveal and hide";
}
