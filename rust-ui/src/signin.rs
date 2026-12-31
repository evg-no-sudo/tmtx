// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use appearance::icon;
use egui::{Margin, Sense, Stroke, vec2};

pub(super) fn input(
    ui: &mut egui::Ui,
    text: &mut String,
    label: &str,
    glyph: usize,
    secret: Option<&mut bool>,
    c: appearance::Colors,
) -> egui::Response {
    let hidden = secret.as_ref().is_some_and(|visible| !**visible);
    let id = ui.make_persistent_id(label);
    let focused = ui.memory(|m| m.has_focus(id));
    let frame = Frame::new()
        .fill(c.soft)
        .corner_radius(10)
        .stroke(Stroke::new(1., if focused { c.accent } else { c.edge }))
        .inner_margin(Margin::symmetric(12, 5));
    frame
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(19., 26.), Sense::hover());
                icon(
                    ui,
                    glyph,
                    r.center(),
                    18.,
                    if focused { c.accent } else { c.dim },
                );
                let w = ui.available_width() - if secret.is_some() { 32. } else { 0. };
                let response = ui.add(
                    egui::TextEdit::singleline(text)
                        .frame(false)
                        .margin(egui::Margin::ZERO)
                        .desired_width(w)
                        .id(id)
                        .hint_text(label)
                        .password(hidden)
                        .font(egui::FontId::proportional(15.)),
                );
                if let Some(visible) = secret {
                    let (r, b) = ui.allocate_exact_size(vec2(24., 26.), Sense::click());
                    icon(
                        ui,
                        10,
                        r.center(),
                        19.,
                        if *visible { c.accent } else { c.dim },
                    );
                    if *visible {
                        ui.painter().line_segment(
                            [r.center() - vec2(7., 7.), r.center() + vec2(7., 7.)],
                            Stroke::new(1.7, c.accent),
                        );
                    }
                    if b.clicked() {
                        *visible = !*visible;
                    }
                    b.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if *visible {
                            gettext!("Скрыть")
                        } else {
                            gettext!("Показать")
                        });
                    if let Some(mut state) =
                        egui::text_edit::TextEditState::load(ui.ctx(), response.id)
                    {
                        state.clear_undoer();
                        state.store(ui.ctx(), response.id);
                    }
                }
                response
            })
            .inner
        })
        .inner
}
impl Preview {
    pub(super) fn resume(&mut self) {
        self.resume_pending = true;
        self.temporary = false;
        self.login_reveal = false;
        self.password = Default::default();
        self.session = Some(Session::start(
            Login {
                mode: Mode::Resume,
                server: String::new(),
                user: String::new(),
                password: Default::default(),
            },
            self.account.slot,
        ));
        self.status.clear();
    }

    pub(super) fn login_mode(&self) -> Mode {
        if self.temporary {
            Mode::Temporary
        } else {
            Mode::Save
        }
    }

    fn settings_button(&mut self, ui: &mut egui::Ui) {
        let rect = egui::Rect::from_min_size(
            ui.max_rect().right_top() + vec2(-122., 14.),
            vec2(108., 32.),
        );
        if self.account.has_others || !self.me.is_empty() {
            let switcher =
                egui::Rect::from_min_size(rect.left_top() - vec2(165., 0.), vec2(156., 32.));
            if ui
                .put(
                    switcher,
                    egui::Button::new(gettext!("Учётные записи")).corner_radius(10),
                )
                .clicked()
            {
                self.account.open = true;
            }
        }
        let picker =
            egui::Rect::from_min_size(ui.max_rect().left_top() + vec2(14., 14.), vec2(128., 32.));
        ui.scope_builder(egui::UiBuilder::new().max_rect(picker), |ui| {
            ui.spacing_mut().interact_size.y = 32.;
            self.language_picker(ui, true);
        });
        let button = egui::Button::new(gettext!("Настройки"))
            .fill(self.appearance.colors().base)
            .corner_radius(10);
        if ui.put(rect, button).clicked() {
            self.settings = true;
        }
        if self.updater.available() {
            ui.painter()
                .circle_filled(rect.right_top(), 4., self.appearance.colors().accent);
        }
    }

    pub(super) fn session_screen(&mut self, ctx: &egui::Context) {
        let c = self.appearance.colors();
        egui::CentralPanel::default()
            .frame(Frame::new().fill(c.wall))
            .show(ctx, |ui| {
                appearance::backdrop(ui, self.appearance);
                let cancelling = self.session.as_ref().is_some_and(Session::stopping);
                let connecting = !self.synced && !self.online && self.me.is_empty();
                if !self.stopping && !cancelling {
                    self.settings_button(ui);
                }
                // Room events can arrive over many frames before the first sync completes.
                let (message, loading) = if self.stopping {
                    (gettext!("Завершаем сеанс…"), true)
                } else if cancelling {
                    (gettext!("Отменяем вход…"), true)
                } else if self.online {
                    (gettext!("Нет доступных зашифрованных комнат"), false)
                } else if !self.status.is_empty() {
                    (self.status.as_str(), false)
                } else if !self.me.is_empty() {
                    (gettext!("Синхронизируем чаты…"), true)
                } else if self.resume_pending {
                    (gettext!("Открываем сохранённый сеанс…"), true)
                } else {
                    (gettext!("Подключаемся к Matrix…"), true)
                };

                let center = ui.max_rect().center();
                let painter = ui.painter();
                painter.image(
                    appearance::texture(ctx, true).id(),
                    egui::Rect::from_center_size(center - vec2(0., 58.), vec2(86., 86.)),
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    egui::Color32::WHITE,
                );
                painter.text(
                    center + vec2(0., 10.),
                    egui::Align2::CENTER_CENTER,
                    "TMTX",
                    appearance::semibold(28.),
                    c.ink,
                );
                painter.text(
                    center + vec2(0., 48.),
                    egui::Align2::CENTER_CENTER,
                    message,
                    egui::FontId::proportional(15.),
                    c.dim,
                );

                // An indeterminate indicator, since Matrix gives no total for initial sync.
                if self.online && !self.stopping && !cancelling {
                    let r = egui::Rect::from_center_size(center + vec2(0., 105.), vec2(166., 40.));
                    if ui
                        .put(
                            r,
                            egui::Button::new(
                                RichText::new(gettext!("Новый чат")).color(c.button_text),
                            )
                            .fill(c.button)
                            .corner_radius(20),
                        )
                        .clicked()
                    {
                        self.create.open();
                    }
                } else if loading {
                    let track =
                        egui::Rect::from_center_size(center + vec2(0., 84.), vec2(176., 4.));
                    painter.rect_filled(track, 2., c.accent.gamma_multiply(0.18));
                    let (time, minimized) =
                        ctx.input(|i| (i.time, i.viewport().minimized == Some(true)));
                    let x = (time * 3.).sin() as f32 * 60.;
                    let bar =
                        egui::Rect::from_center_size(track.center() + vec2(x, 0.), vec2(56., 4.));
                    painter.rect_filled(bar, 2., c.accent);
                    if !minimized && !self.settings {
                        ctx.request_repaint_after(std::time::Duration::from_millis(40));
                    }
                }
                if connecting
                    && !self.stopping
                    && !cancelling
                    && let Some(session) = self.session.as_mut()
                {
                    let seconds = session.started.elapsed().as_secs();
                    if seconds >= 8 {
                        ui.painter().text(
                            center + vec2(0., 108.),
                            egui::Align2::CENTER_CENTER,
                            gettext!(
                                "Время ожидания · {0}",
                                format!("{}:{:02}", seconds / 60, seconds % 60)
                            ),
                            egui::FontId::proportional(13.),
                            c.dim,
                        );
                    }
                    let rect =
                        egui::Rect::from_center_size(center + vec2(0., 146.), vec2(152., 38.));
                    let cancel = ui.put(
                        rect,
                        egui::Button::new(RichText::new(gettext!("Отмена")).color(c.ink))
                            .fill(c.soft)
                            .corner_radius(19),
                    );
                    let escape = !self.settings
                        && !self.updater.prompt_pending()
                        && ctx.memory(|m| m.top_modal_layer().is_none())
                        && !egui::Popup::is_any_open(ctx)
                        && ctx
                            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                    if cancel.clicked() || escape {
                        // Keep pumping events until End. Dropping Session here would join the worker on the UI thread.
                        session.stop();
                    }
                }
            });
    }

    pub fn login(&mut self, ctx: &egui::Context) {
        let c = self.appearance.colors();
        let panel = egui::CentralPanel::default().frame(Frame::new().fill(c.wall));
        panel.show(ctx, |ui| {
            appearance::backdrop(ui,self.appearance);
            let short=ui.available_height()<575.;
            let w=408.;
            let h:f32=if short{382.}else{440.}
                + if self.login_options {58.}else{0.}
                + if self.resume_pending {30.}else{0.}
                + if self.status.is_empty(){0.}else{54.};
            self.settings_button(ui);
            let bounds=egui::Rect::from_center_size(ui.max_rect().center(),vec2(w,h.min(ui.max_rect().height())));
            ui.scope_builder(egui::UiBuilder::new().max_rect(bounds),|ui|{
                egui::ScrollArea::vertical().auto_shrink([false,true]).show(ui,|ui|{
                ui.spacing_mut().item_spacing.y=0.;
                Frame::new().fill(c.base).corner_radius(22).stroke(Stroke::new(1.,c.edge)).show(ui,|ui|{
                    ui.set_width(w-2.);
                    let (r,_)=ui.allocate_exact_size(vec2(w-2.,if short{73.}else{106.}),Sense::hover());
                    let size=if short{46.}else{68.};
                    ui.painter().image(appearance::texture(ctx,true).id(),egui::Rect::from_center_size(r.center()+vec2(0.,9.),vec2(size,size)),egui::Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),egui::Color32::WHITE);
                    Frame::new().inner_margin(Margin::symmetric(27,if short{8}else{15})).show(ui,|ui|{
                        ui.set_width(w-56.);
                        ui.spacing_mut().item_spacing.y=if short{6.}else{10.};
                        ui.vertical_centered(|ui|{
                            ui.label(RichText::new(gettext!("Вход в TMTX")).font(appearance::semibold(23.)));
                            ui.label(RichText::new(gettext!("Используйте свою учётную запись Matrix")).color(c.dim).size(13.));
                            input(ui,&mut self.server,"https://matrix.example.org",8,None,c);
                            input(ui,&mut self.user,gettext!("Имя пользователя"),2,None,c);
                            let field=input(ui,&mut self.password,gettext!("Пароль"),9,Some(&mut self.login_reveal),c);
                            let ready=network::server(&self.server).is_some()&&!self.user.trim().is_empty()&&!self.password.is_empty();
                            let clicked=ui.add_enabled_ui(ready,|ui|ui.add_sized([w-56.,39.],egui::Button::new(RichText::new(if self.temporary {gettext!("Войти временно")}else{gettext!("Войти")}).strong().size(16.).color(c.button_text)).fill(c.button).corner_radius(10))).inner.clicked();
                            if ready && (clicked||(field.lost_focus()&&ui.input(|i|i.key_pressed(egui::Key::Enter)))){
                                self.login_reveal=false;
                                self.session=Some(Session::start(Login{mode:self.login_mode(),server:self.server.clone(),user:self.user.clone(),password:std::mem::take(&mut self.password)},self.account.slot));
                                self.status.clear();
                            }
                            if !self.status.is_empty(){ui.colored_label(c.warning,&self.status);}
                            if self.resume_pending && self.session.is_none() && ui.link(gettext!("Продолжить сохранённый сеанс")).clicked(){
                                self.resume();
                            }
                            let options=ui.link(gettext!("Дополнительные параметры"));
                            let at = options.rect.right_center()+vec2(12.,0.);
                            let arrow=ui.interact(egui::Rect::from_center_size(at,vec2(22.,20.)),options.id.with("arrow"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                            let dy=if self.login_options {-2.}else{2.};
                            ui.painter().line(vec![at+vec2(-4.,-dy),at+vec2(0.,dy),at+vec2(4.,-dy)],Stroke::new(1.3,c.accent));
                            if options.clicked() || arrow.clicked(){self.login_options=!self.login_options;}
                            if self.login_options {
                                ui.checkbox(&mut self.temporary,gettext!("Временный сеанс"));
                                ui.label(RichText::new(gettext!("После закрытия приложения потребуется новый вход.")).color(c.dim).size(12.));
                            }
                        });
                    });
                });
                });
            });
        });
    }
}
