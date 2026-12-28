// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use network::{Action, Job};

pub struct Edit {
    pub target: String,
    pub sender: String,
    pub text: formatting::Body,
    pub ts: u64,
}
impl Room {
    pub fn edited(&self, msg: &Message) -> Option<&formatting::Body> {
        self.edits
            .iter()
            .filter(|(_, e)| e.target == msg.id && e.sender == msg.sender && msg.media.is_none())
            .max_by_key(|(id, e)| (e.ts, *id))
            .map(|(_, e)| &e.text)
    }
    pub fn body<'a>(&'a self, m: &'a Message) -> &'a str {
        self.formatted(m)
    }
    pub fn formatted<'a>(&'a self, m: &'a Message) -> &'a formatting::Body {
        self.edited(m).unwrap_or(&m.body)
    }
    pub fn edit(
        &mut self,
        target: String,
        event: String,
        sender: String,
        text: formatting::Body,
        ts: u64,
    ) {
        if self.edits.len() >= 1024 {
            if let Some(old) = self
                .edits
                .iter()
                .min_by_key(|(_, e)| e.ts)
                .map(|(k, _)| k.clone())
            {
                self.edits.remove(&old);
            }
        }
        self.edits.insert(
            event,
            Edit {
                target,
                sender,
                text,
                ts,
            },
        );
    }
    pub fn can_delete(&self, msg: &Message, me: &str) -> bool {
        self.rights.delete(msg.sender == me)
    }
    fn selected_messages(&self, ids: &BTreeSet<String>) -> Vec<Message> {
        self.visible()
            .iter()
            .filter(|m| ids.contains(&m.id))
            .map(|m| {
                let mut copy = m.clone();
                copy.body = self.formatted(m).clone();
                copy
            })
            .collect()
    }
}

pub enum Prompt {
    Edit(String, String),
    Delete(BTreeSet<String>),
    Forward(BTreeSet<String>, Option<Id>, bool),
    Pin(String, bool),
}
pub fn bar(ui: &mut egui::Ui, room: &mut Room, me: &str, prompt: &mut Option<Prompt>) {
    let ids = room.selected.clone();
    let messages = room.selected_messages(&ids);
    if ids.len() != messages.len() {
        room.selected = messages.iter().map(|m| m.id.clone()).collect();
    }
    if !messages.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.strong(gettext!("Выбрано: {0}", messages.len()));
            if ui.button(gettext!("Копировать")).clicked() {
                ui.ctx().copy_text(
                    messages
                        .iter()
                        .map(|m| &*m.body)
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            if ui.button(gettext!("Переслать")).clicked() {
                *prompt = Some(Prompt::Forward(room.selected.clone(), None, true));
            }
            if messages.iter().all(|m| room.can_delete(m, me))
                && ui.button(gettext!("Удалить")).clicked()
            {
                *prompt = Some(Prompt::Delete(room.selected.clone()));
            }
            if ui.button(gettext!("Отмена")).clicked() {
                room.selected.clear();
            }
        });
    } else if !room.pins.is_empty() {
        egui::CollapsingHeader::new(gettext!("Закреплено · {0}", room.pins.len()))
            .id_salt(&room.id)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(100.)
                    .show(ui, |ui| {
                        let mut open = None;
                        for pin in &room.pins {
                            ui.horizontal(|ui| {
                                if let Some(i) = room.visible().iter().position(|m| m.id == *pin) {
                                    if ui
                                        .add(
                                            egui::Label::new(room.body(&room.visible()[i]))
                                                .truncate()
                                                .sense(egui::Sense::click()),
                                        )
                                        .clicked()
                                    {
                                        ui.memory_mut(|m| m.data.insert_temp("jump".into(), i));
                                    }
                                } else {
                                    if ui
                                        .add_enabled(
                                            !room.loading,
                                            egui::Button::new(gettext!("Показать в истории")),
                                        )
                                        .clicked()
                                    {
                                        open = Some(pin.clone());
                                    }
                                }
                                if room.rights.pin
                                    && ui.small_button(gettext!("Открепить")).clicked()
                                {
                                    *prompt = Some(Prompt::Pin(pin.clone(), false));
                                }
                            });
                        }
                        room.open_pin = open;
                    });
            });
    }
}
impl Preview {
    pub fn action_dialog(&mut self, ctx: &egui::Context) {
        let Some((id, mut prompt)) = self.prompt.take() else {
            return;
        };
        let Some(room) = self
            .current
            .and_then(|i| self.rooms.get(i))
            .filter(|r| r.id.as_ref() == Some(&id))
        else {
            return;
        };
        let mut action = None;
        let c = self.appearance.colors();
        let modal = dialogs::sheet(ctx,"operation",c).show(ctx, |ui| {
            ui.set_width(420.);
            let title=match &prompt {
                Prompt::Edit(..)=>gettext!("Изменить сообщение").into(),
                Prompt::Delete(ids)=>gettext!("Удалить для всех · {0}?",ids.len()),
                Prompt::Forward(ids,..)=>gettext!("Переслать · {0}",ids.len()),
                Prompt::Pin(_,pin)=>if *pin{gettext!("Закрепить сообщение")}else{gettext!("Открепить сообщение")}.into(),
            };
            dialogs::header(ui,1,&title,c);
            ui.add(egui::Label::new(RichText::new(&room.title).color(c.dim)).truncate()).on_hover_text(&room.title);
            let ready=self.online&&!self.stopping&&!self.paste.busy()&&!self.media.busy()&&!self.working;
            match &mut prompt{
                Prompt::Edit(target,text)=>{
                    egui::ScrollArea::vertical().max_height(125.).show(ui,|ui|{
                        let id=ui.make_persistent_id(("edit", &*target));
                        formatting::shortcuts(ui,id,text);
                        ui.add(egui::TextEdit::multiline(text).id(id).margin(egui::Margin::same(10)).desired_rows(3).desired_width(f32::INFINITY))
                            .context_menu(|ui|formatting::menu(ui,id,text));
                    });
                    let allowed=room.visible().iter().any(|m|&m.id==target&&m.sender==self.me&&m.media.is_none());
                    if dialogs::actions(ui,gettext!("Сохранить"),ready&&allowed&&!text.trim().is_empty(),c){
                        action=Some(Action::Edit(target.clone(),text.clone()));
                    }
                }
                Prompt::Delete(ids)=>{
                    let items=room.selected_messages(ids);
                    ui.label(gettext!("Отменить удаление нельзя."));
                    let allowed=items.len()==ids.len()&&!items.is_empty()&&items.iter().all(|m|room.can_delete(m,&self.me));
                    if dialogs::actions(ui,gettext!("Удалить для всех"),ready&&allowed,appearance::Colors{button:c.warning,button_text:c.base,..c}){
                        action=Some(Action::Delete(items));
                    }
                }
                Prompt::Forward(ids,to,credit)=>{
                    settings::switch(ui,credit,gettext!("Указать Matrix ID автора"),c);
                    egui::ScrollArea::vertical().max_height(150.).show(ui,|ui|{
                        for r in &self.rooms{
                            if let Some(other)=r.id.as_ref().filter(|o|**o!=id){
                                let b=egui::Button::new(&r.title).selected(to.as_ref()==Some(other)).truncate().corner_radius(10);
                                if ui.add_sized([ui.available_width(),32.],b).on_hover_text(other.as_str()).clicked(){*to=Some(other.clone());}
                            }
                        }
                    });
                    let dest=to.as_ref().filter(|d|self.rooms.iter().any(|r|r.id.as_ref()==Some(d)));
                    if let Some(d)=dest{ui.add(egui::Label::new(d.as_str()).truncate()).on_hover_text(d.as_str());}
                    let items=room.selected_messages(ids);
                    if dialogs::actions(ui,gettext!("Переслать сюда"),ready&&items.len()==ids.len()&&!items.is_empty()&&dest.is_some(),c)
                        && let Some(dest)=dest {
                        action=Some(Action::Forward(dest.clone(),items,*credit));
                    }
                }
                Prompt::Pin(event,pin)=>{
                    ui.label(gettext!("Закрепления видны участникам комнаты. Сервер видит идентификатор сообщения."));
                    if dialogs::actions(ui,if *pin{gettext!("Закрепить")}else{gettext!("Открепить")},ready&&room.rights.pin&&(!*pin||room.has_target(event)),c){
                        action=Some(Action::Pin(event.clone(),*pin));
                    }
                }
            }
        });
        if let Some(action) = action {
            if self
                .session
                .as_ref()
                .is_some_and(|s| s.request(Command::Job(id.clone(), Job::Action(action))))
            {
                self.working = true;
                return;
            }
        }
        if !modal.should_close() {
            self.prompt = Some((id, prompt));
        }
    }
}

pub fn reaction_icon(ctx: &egui::Context, i: usize) -> egui::Image<'static> {
    let key = egui::Id::new("reactions-atlas");
    let texture = ctx
        .data(|data| data.get_temp::<egui::TextureHandle>(key))
        .unwrap_or_else(|| {
            let pixels =
                eframe::icon_data::from_png_bytes(include_bytes!("../reactions.png")).unwrap();
            let t = ctx.load_texture(
                "reactions",
                egui::ColorImage::from_rgba_unmultiplied(
                    [pixels.width as usize, pixels.height as usize],
                    &pixels.rgba,
                ),
                Default::default(),
            );
            ctx.data_mut(|d| d.insert_temp(key, t.clone()));
            t
        });
    egui::Image::new((texture.id(), egui::vec2(21., 21.))).uv(egui::Rect::from_min_size(
        egui::pos2((i % 4) as f32 / 4., (i / 4) as f32 / 4.),
        egui::vec2(0.25, 0.25),
    ))
}
