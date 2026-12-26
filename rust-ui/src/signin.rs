// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use appearance::icon;
use egui::{Margin, Sense, Stroke, vec2};

fn input(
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
                            "Скрыть пароль"
                        } else {
                            "Показать пароль"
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
    pub(super) fn resume(&mut self, ctx: &egui::Context) {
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
            ctx.clone(),
        ));
        self.status = "Открываем сохранённый сеанс…".into();
    }

    pub(super) fn login_mode(&self) -> Mode {
        if self.temporary {
            Mode::Temporary
        } else {
            Mode::Save
        }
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
            let settings=egui::Rect::from_min_size(egui::pos2(ui.max_rect().right()-122.,14.),vec2(108.,32.));
            if ui.put(settings,egui::Button::new("Настройки").fill(c.base).corner_radius(10)).clicked(){self.settings=true;}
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
                            ui.label(RichText::new("Вход в TMTX").font(appearance::semibold(23.)));
                            ui.label(RichText::new("Используйте свою учётную запись Matrix").color(c.dim).size(13.));
                            input(ui,&mut self.server,"https://matrix.example.org",8,None,c);
                            input(ui,&mut self.user,"Имя пользователя",2,None,c);
                            let field=input(ui,&mut self.password,"Пароль",9,Some(&mut self.login_reveal),c);
                            let ready=network::server(&self.server).is_some()&&!self.user.trim().is_empty()&&!self.password.is_empty();
                            let clicked=ui.add_enabled_ui(ready,|ui|ui.add_sized([w-56.,39.],egui::Button::new(RichText::new(if self.temporary {"Войти временно"}else{"Войти"}).strong().size(16.).color(c.button_text)).fill(c.button).corner_radius(10))).inner.clicked();
                            if ready && (clicked||(field.lost_focus()&&ui.input(|i|i.key_pressed(egui::Key::Enter)))){
                                self.login_reveal=false;
                                self.session=Some(Session::start(Login{mode:self.login_mode(),server:self.server.clone(),user:self.user.clone(),password:std::mem::take(&mut self.password)},ctx.clone()));
                                self.status="Подключение…".into();
                            }
                            if !self.status.is_empty(){ui.colored_label(c.warning,&self.status);}
                            if self.resume_pending && self.session.is_none() && ui.link("Продолжить сохранённый сеанс").clicked(){
                                self.resume(ctx);
                            }
                            let options=ui.link("Дополнительные параметры");
                            let at = options.rect.right_center()+vec2(12.,0.);
                            let arrow=ui.interact(egui::Rect::from_center_size(at,vec2(22.,20.)),options.id.with("arrow"),Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                            let dy=if self.login_options {-2.}else{2.};
                            ui.painter().line(vec![at+vec2(-4.,-dy),at+vec2(0.,dy),at+vec2(4.,-dy)],Stroke::new(1.3,c.accent));
                            if options.clicked() || arrow.clicked(){self.login_options=!self.login_options;}
                            if self.login_options {
                                ui.checkbox(&mut self.temporary,"Временный сеанс");
                                ui.label(RichText::new("После закрытия приложения потребуется новый вход.").color(c.dim).size(12.));
                            }
                        });
                    });
                });
                });
            });
        });
    }
}
