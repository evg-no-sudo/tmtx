// SPDX-License-Identifier: GPL-3.0-or-later
#include "dialogs/dialogs_filter_sidebar.h"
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
    qInfo() << "OK: two spaces, all chats, rooms, translation, secret mask, reveal and hide";
}
