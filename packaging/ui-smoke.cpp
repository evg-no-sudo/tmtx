// SPDX-License-Identifier: GPL-3.0-or-later
#include "dialogs/dialogs_filter_sidebar.h"
#include "dialogs/dialogs_inner.h"
#include "history/history_list.h"
#include "ui/secret_field.h"
#include <QApplication>
#include <QMenu>
#include <QMouseEvent>
#include <QTranslator>
#include <QDebug>
using namespace TeleMatrix;
#define CHECK(x) do { if (!(x)) qFatal("Failed: " #x); } while (false)
int main(int argc, char **argv) {
    QApplication app(argc, argv);
    QTranslator ru;
    CHECK(ru.load(":/translations/telematrix_ru.qm"));
    app.installTranslator(&ru);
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
