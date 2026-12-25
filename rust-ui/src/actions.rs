// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use network::{Action, Job};

pub struct Edit {
    pub target: String,
    pub sender: String,
    pub text: String,
    pub ts: u64,
}
impl Room {
    pub fn edited(&self, msg: &Message) -> Option<&str> {
        self.edits
            .iter()
            .filter(|(_, e)| e.target == msg.id && e.sender == msg.sender && msg.media.is_none())
            .max_by_key(|(id, e)| (e.ts, *id))
            .map(|(_, e)| e.text.as_str())
    }
    pub fn body<'a>(&'a self, m: &'a Message) -> &'a str {
        self.edited(m).unwrap_or(&m.body)
    }
    pub fn edit(&mut self, target: String, event: String, sender: String, text: String, ts: u64) {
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
                copy.body = self.body(m).to_owned();
                copy
            })
            .collect()
    }
}

pub enum Prompt {
    Edit(String, String),
    Delete(BTreeSet<String>),
    Forward(BTreeSet<String>, Option<Id>),
    Pin(String, bool),
}
pub fn menu(
    ui: &mut egui::Ui,
    room: &Room,
    m: &Message,
    me: &str,
    prompt: &mut Option<Prompt>,
    toggle: &mut Option<String>,
) {
    let single = || BTreeSet::from([m.id.clone()]);
    if m.sender == me && m.media.is_none() && ui.button("Изменить").clicked() {
        *prompt = Some(Prompt::Edit(m.id.clone(), room.body(m).into()));
        ui.close();
    }
    ui.horizontal(|ui| {
        if ui.button("Переслать").clicked() {
            *prompt = Some(Prompt::Forward(single(), None));
            ui.close();
        }
        if ui.button("Выбрать").clicked() {
            *toggle = Some(m.id.clone());
            ui.close();
        }
    });
    ui.horizontal(|ui| {
        if room.rights.pin {
            let pinned = room.pins.contains(&m.id);
            if ui
                .button(if pinned {
                    "Открепить"
                } else {
                    "Закрепить"
                })
                .clicked()
            {
                *prompt = Some(Prompt::Pin(m.id.clone(), !pinned));
                ui.close();
            }
        }
        if room.can_delete(m, me) && ui.button("Удалить").clicked() {
            *prompt = Some(Prompt::Delete(single()));
            ui.close();
        }
    });
}

pub fn bar(ui: &mut egui::Ui, room: &mut Room, me: &str, prompt: &mut Option<Prompt>) {
    let ids = room.selected.clone();
    let messages = room.selected_messages(&ids);
    if ids.len() != messages.len() {
        room.selected = messages.iter().map(|m| m.id.clone()).collect();
    }
    if !messages.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("Выбрано: {}", messages.len()));
            if ui.button("Копировать").clicked() {
                ui.ctx().copy_text(
                    messages
                        .iter()
                        .map(|m| m.body.as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            if ui.button("Переслать").clicked() {
                *prompt = Some(Prompt::Forward(room.selected.clone(), None));
            }
            if messages.iter().all(|m| room.can_delete(m, me)) && ui.button("Удалить").clicked()
            {
                *prompt = Some(Prompt::Delete(room.selected.clone()));
            }
            if ui.button("Отмена").clicked() {
                room.selected.clear();
            }
        });
    } else if !room.pins.is_empty() {
        egui::CollapsingHeader::new(format!("Закреплено · {}", room.pins.len()))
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
                                            egui::Button::new("Показать в истории"),
                                        )
                                        .clicked()
                                    {
                                        open = Some(pin.clone());
                                    }
                                }
                                if room.rights.pin && ui.small_button("Открепить").clicked()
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
            .rooms
            .get(self.current)
            .filter(|r| r.id.as_ref() == Some(&id))
        else {
            return;
        };
        let mut action = None;
        let mut cancel = false;
        let modal=egui::Modal::new("operation".into()).show(ctx,|ui|{
 ui.set_width(365.);
 ui.label(format!("Чат «{}»",room.title));
 let ready=self.online&&!self.stopping&&!self.paste.busy()&&!self.media.busy()&&!self.working;
 match &mut prompt{
 Prompt::Edit(target,text)=>{
 ui.heading("Изменить сообщение");
 ui.add(egui::TextEdit::multiline(text).desired_rows(3));
 let allowed=room.visible().iter().any(|m|&m.id==target&&m.sender==self.me&&m.media.is_none());
 if ui.add_enabled(ready&&allowed&&!text.trim().is_empty(),egui::Button::new("Сохранить")).clicked(){action=Some(Action::Edit(target.clone(),text.clone()));}
 }
 Prompt::Delete(ids)=>{
 let items=room.selected_messages(ids);
 ui.heading(format!("Удалить для всех · {}?",items.len()));
 ui.label("Отменить удаление нельзя.");
 let allowed=items.len()==ids.len()&&!items.is_empty()&&items.iter().all(|m|room.can_delete(m,&self.me));
 if ui.add_enabled(ready&&allowed,egui::Button::new("Удалить для всех")).clicked(){action=Some(Action::Delete(items));}
 }
 Prompt::Forward(ids,to)=>{
 ui.heading(format!("Переслать · {}",ids.len()));
 ui.label("Получатели увидят содержимое без имени исходного автора.");
 egui::ScrollArea::vertical().max_height(154.).show(ui,|ui|{
 for r in &self.rooms{
 if let Some(other)=r.id.as_ref().filter(|o|**o!=id){
 ui.selectable_value(to,Some(other.clone()),&r.title).on_hover_text(other.as_str());
 }
 }
 });
 if let Some(dest)=to.as_ref().filter(|d|self.rooms.iter().any(|r|r.id.as_ref()==Some(d))){
 ui.label(dest.as_str());
 let items=room.selected_messages(ids);
 if ui.add_enabled(ready&&items.len()==ids.len()&&!items.is_empty(),egui::Button::new("Переслать сюда")).clicked(){action=Some(Action::Forward(dest.clone(),items));}
 }
 }
 Prompt::Pin(event,pin)=>{
 ui.label("Закрепления видны участникам комнаты. Сервер видит идентификатор сообщения.");
 if ui.add_enabled(ready&&room.rights.pin&&(!*pin||room.has_target(event)),egui::Button::new(if *pin{"Закрепить"}else{"Открепить"})).clicked(){action=Some(Action::Pin(event.clone(),*pin));}
 }
 }
 cancel=ui.button("Отмена").clicked();
 });
        if let Some(action) = action {
            if self
                .session
                .as_ref()
                .is_some_and(|s| s.request(Command::Job(id.clone(), Job::Action(action))))
            {
                self.working = true;
                self.notice.clear();
                return;
            }
        }
        if !cancel && !modal.should_close() {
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
