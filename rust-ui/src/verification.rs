// SPDX-License-Identifier: GPL-3.0-or-later
use crate::network::Update;
use futures_util::StreamExt;
use matrix_sdk::{
    Client,
    encryption::verification::{
        SasState, Verification, VerificationRequest, VerificationRequestState as State,
    },
    ruma::events::{
        ToDeviceEvent,
        key::verification::{
            VerificationMethod, request::ToDeviceKeyVerificationRequestEventContent,
        },
    },
};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Duration, timeout},
};

pub type Symbols = [(&'static str, &'static str); 7];

pub enum Stage {
    Invite(String),
    Waiting,
    Compare(String, Symbols),
    Confirmed,
    Finished(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Accept,
    Match,
    Mismatch,
    Cancel,
}

pub struct Dialog {
    pub stage: Stage,
    pub answer: Option<oneshot::Sender<Answer>>,
}

fn prompt(post: &impl Fn(Update), stage: Stage) -> oneshot::Receiver<Answer> {
    let (tx, rx) = oneshot::channel();
    post(Update::Verification(Dialog {
        stage,
        answer: Some(tx),
    }));
    rx
}

pub enum Start {
    Outgoing,
    Incoming(String),
}

pub fn listen(client: &Client) -> (mpsc::Sender<Start>, mpsc::Receiver<Start>) {
    let (tx, rx) = mpsc::channel(4);
    let incoming = tx.clone();
    client.add_event_handler(
        move |ev: ToDeviceEvent<ToDeviceKeyVerificationRequestEventContent>, client: Client| {
            let incoming = incoming.clone();
            async move {
                if Some(ev.sender.as_ref()) == client.user_id()
                    && Some(ev.content.from_device.as_ref()) != client.device_id()
                    && ev.content.methods.contains(&VerificationMethod::SasV1)
                {
                    let _ =
                        incoming.try_send(Start::Incoming(ev.content.transaction_id.to_string()));
                }
            }
        },
    );
    (tx, rx)
}

const FAILED: &str = gettext_noop!("Проверка не завершена. Повторите запрос.");
pub const CANCELLED: &str = gettext_noop!("Проверка отменена.");
const EXPIRED: &str = gettext_noop!("Время проверки истекло.");
pub const SUCCESS: &str = gettext_noop!("Проверка устройства завершена.");

async fn outgoing(client: &Client) -> Option<VerificationRequest> {
    let identity = client
        .encryption()
        .request_user_identity(client.user_id()?)
        .await
        .ok()??;
    identity
        .request_verification_with_methods(vec![VerificationMethod::SasV1])
        .await
        .ok()
}

pub async fn serve(client: &Client, mut rx: mpsc::Receiver<Start>, post: &impl Fn(Update)) {
    let Some(me) = client.user_id() else { return };
    while let Some(start) = rx.recv().await {
        let finish = |s| {
            post(Update::Verification(Dialog {
                stage: Stage::Finished(s),
                answer: None,
            }))
        };
        let req = match start {
            Start::Outgoing => {
                let mut cancel = prompt(post, Stage::Waiting);
                let result = tokio::select! {
                    result=timeout(Duration::from_secs(30),outgoing(client))=>result,
                    _=&mut cancel=>{finish(CANCELLED);continue;}
                };
                let Ok(Some(r)) = result else {
                    finish(gettext!(
                        "Не удалось отправить запрос. Проверьте сеть и наличие доверенного устройства."
                    ));
                    continue;
                };
                r
            }
            Start::Incoming(flow) => {
                let Some(r) = client
                    .encryption()
                    .get_verification_request(me, &flow)
                    .await
                else {
                    continue;
                };
                if r.we_started() || !matches!(r.state(), State::Requested { .. }) {
                    continue;
                }
                r
            }
        };
        if !req.is_self_verification()
            || req.room_id().is_some()
            || req.other_user_id() != me
            || req.is_passive()
        {
            finish(crate::i18n::gettext(FAILED));
            continue;
        }
        let status = match timeout(Duration::from_secs(300), drive(&req, post)).await {
            Ok(Ok(())) => SUCCESS,
            Ok(Err(reason)) => reason,
            Err(_) => crate::i18n::gettext(EXPIRED),
        };
        if status != SUCCESS && !req.is_done() && !req.is_cancelled() && !req.is_passive() {
            let _ = timeout(Duration::from_secs(6), req.cancel()).await;
        }
        finish(status);
        // Never start a stale queued verification after another flow finishes.
        while rx.try_recv().is_ok() {}
    }
}

async fn drive(req: &VerificationRequest, post: &impl Fn(Update)) -> Result<(), &'static str> {
    // Subscribe before reading the snapshot: SDK streams only emit changes.
    let stream = req.changes();
    let mut changes = futures_util::stream::iter([req.state()]).chain(stream);
    let mut accepted = req.we_started();
    let mut started = false;
    let mut answer = prompt(post, Stage::Waiting);
    loop {
        tokio::select! {
            action=&mut answer=>{
                match action{
                    Ok(Answer::Accept) if !accepted && matches!(req.state(),State::Requested{..})=>{
                        accepted=true;
                        answer=prompt(post,Stage::Waiting);
                        req.accept_with_methods(vec![VerificationMethod::SasV1]).await.map_err(|_|crate::i18n::gettext(FAILED))?;
                    }
                    _=>return Err(CANCELLED)
                }
            }
            change=changes.next()=>{
                if req.is_passive(){return Err(CANCELLED)}
                match change.ok_or(crate::i18n::gettext(FAILED))?{
                    State::Created{..}=>(),
                    State::Requested{other_device_data,..} if !accepted=>{
                        answer=prompt(post,Stage::Invite(other_device_data.device_id().to_string()));
                    }
                    State::Ready{their_methods,..} if accepted=>{
                        if !their_methods.contains(&VerificationMethod::SasV1){return Err(gettext!("Устройство не поддерживает проверку по эмодзи."))}
                        if req.we_started() && !started{
                            started=true;
                            req.start_sas().await.map_err(|_|crate::i18n::gettext(FAILED))?;
                        }
                    }
                    State::Transitioned{verification:Verification::SasV1(sas)} if accepted && sas.is_self_verification()=>{
                        return compare(req,sas,answer,post).await;
                    }
                    State::Cancelled(_)=>return Err(CANCELLED),
                    _=>return Err(crate::i18n::gettext(FAILED))
                }
            }
        }
    }
}

async fn compare(
    req: &VerificationRequest,
    sas: matrix_sdk::encryption::verification::SasVerification,
    mut answer: oneshot::Receiver<Answer>,
    post: &impl Fn(Update),
) -> Result<(), &'static str> {
    if !sas.we_started() {
        sas.accept()
            .await
            .map_err(|_| crate::i18n::gettext(FAILED))?;
    }
    let stream = sas.changes();
    let mut states = futures_util::stream::iter([sas.state()]).chain(stream);
    let mut shown = false;
    let mut confirmed = false;
    loop {
        tokio::select! {
            state=states.next()=>match state.ok_or(crate::i18n::gettext(FAILED))?{
                SasState::KeysExchanged{..} if !shown=>{
                    let symbols=sas.emoji().ok_or(gettext!("Устройство не согласовало эмодзи."))?.map(|e|(e.symbol,label(e.description)));
                    shown=true;
                    answer=prompt(post,Stage::Compare(sas.other_device().device_id().to_string(),symbols));
                }
                SasState::Cancelled(_)=>return Err(CANCELLED),
                SasState::Done{..} if confirmed && sas.is_done()=>return Ok(()),
                SasState::Done{..}=>return Err(crate::i18n::gettext(FAILED)),
                _=>()
            },
            action=&mut answer=>{
                match action{
                    Ok(Answer::Match) if shown && !confirmed && matches!(sas.state(),SasState::KeysExchanged{..}) && !req.is_passive() && !req.is_cancelled()=>{
                        answer=prompt(post,Stage::Confirmed);
                        sas.confirm().await.map_err(|_|crate::i18n::gettext(FAILED))?;
                        confirmed=true;
                    }
                    Ok(Answer::Mismatch)=>{
                        let _=sas.mismatch().await;
                        return Err(gettext!("Эмодзи не совпали. Проверка отклонена."));
                    }
                    _=>{let _=sas.cancel().await;return Err(CANCELLED)}
                }
            }
        }
    }
}

fn label(name: &'static str) -> &'static str {
    match name {
        "Dog" => gettext!("Собака"),
        "Cat" => gettext!("Кошка"),
        "Lion" => gettext!("Лев"),
        "Horse" => gettext!("Лошадь"),
        "Unicorn" => gettext!("Единорог"),
        "Pig" => gettext!("Свинья"),
        "Elephant" => gettext!("Слон"),
        "Rabbit" => gettext!("Кролик"),
        "Panda" => gettext!("Панда"),
        "Rooster" => gettext!("Петух"),
        "Penguin" => gettext!("Пингвин"),
        "Turtle" => gettext!("Черепаха"),
        "Fish" => gettext!("Рыба"),
        "Octopus" => gettext!("Осьминог"),
        "Butterfly" => gettext!("Бабочка"),
        "Flower" => gettext!("Цветок"),
        "Tree" => gettext!("Дерево"),
        "Cactus" => gettext!("Кактус"),
        "Mushroom" => gettext!("Гриб"),
        "Globe" => gettext!("Земля"),
        "Moon" => gettext!("Луна"),
        "Cloud" => gettext!("Облако"),
        "Fire" => gettext!("Огонь"),
        "Banana" => gettext!("Банан"),
        "Apple" => gettext!("Яблоко"),
        "Strawberry" => gettext!("Клубника"),
        "Corn" => gettext!("Кукуруза"),
        "Pizza" => gettext!("Пицца"),
        "Cake" => gettext!("Торт"),
        "Heart" => gettext!("Сердце"),
        "Smiley" => gettext!("Улыбка"),
        "Robot" => gettext!("Робот"),
        "Hat" => gettext!("Шляпа"),
        "Glasses" => gettext!("Очки"),
        "Spanner" => gettext!("Гаечный ключ"),
        "Santa" => gettext!("Дед Мороз"),
        "Thumbs Up" => gettext!("Палец вверх"),
        "Umbrella" => gettext!("Зонт"),
        "Hourglass" => gettext!("Песочные часы"),
        "Clock" => gettext!("Часы"),
        "Gift" => gettext!("Подарок"),
        "Light Bulb" => gettext!("Лампочка"),
        "Book" => gettext!("Книга"),
        "Pencil" => gettext!("Карандаш"),
        "Paperclip" => gettext!("Скрепка"),
        "Scissors" => gettext!("Ножницы"),
        "Lock" => gettext!("Замок"),
        "Key" => gettext!("Ключ"),
        "Hammer" => gettext!("Молоток"),
        "Telephone" => gettext!("Телефон"),
        "Flag" => gettext!("Флаг"),
        "Train" => gettext!("Поезд"),
        "Bicycle" => gettext!("Велосипед"),
        "Aeroplane" => gettext!("Самолёт"),
        "Rocket" => gettext!("Ракета"),
        "Trophy" => gettext!("Кубок"),
        "Ball" => gettext!("Мяч"),
        "Guitar" => gettext!("Гитара"),
        "Trumpet" => gettext!("Труба"),
        "Bell" => gettext!("Колокол"),
        "Anchor" => gettext!("Якорь"),
        "Headphones" => gettext!("Наушники"),
        "Folder" => gettext!("Папка"),
        "Pin" => gettext!("Кнопка"),
        _ => name,
    }
}

// Rendered from Noto Color Emoji. The order follows the Matrix SAS table.
const ICONS: &str = "🐶🐱🦁🐎🦄🐷🐘🐰🐼🐓🐧🐢🐟🐙🦋🌷🌳🌵🍄🌏🌙☁🔥🍌🍎🍓🌽🍕🎂❤😀🤖🎩👓🔧🎅👍☂⌛⏰🎁💡📕✏📎✂🔒🔑🔨☎🏁🚂🚲✈🚀🏆⚽🎸🎺🔔⚓🎧📁📌";
pub(crate) fn cell(symbol: &str) -> Option<eframe::egui::Rect> {
    use eframe::egui::{Rect, pos2, vec2};
    let symbol = symbol.trim_end_matches('\u{fe0f}');
    let i = ICONS
        .chars()
        .position(|c| symbol.starts_with(c) && symbol.len() == c.len_utf8())?;
    Some(Rect::from_min_size(
        pos2((i % 8) as f32 / 8., (i / 8) as f32 / 8.),
        vec2(0.125, 0.125),
    ))
}
pub(crate) fn atlas(ctx: &eframe::egui::Context) -> eframe::egui::TextureHandle {
    use eframe::egui::{ColorImage, Id, TextureHandle, TextureOptions};
    let key = Id::new("matrix_sas_atlas");
    if let Some(texture) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return texture;
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../sas.png"))
        .expect("embedded SAS emoji");
    let image =
        ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
    let texture = ctx.load_texture("matrix_sas", image, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, texture.clone()));
    texture
}
impl Dialog {
    pub fn window(&mut self, ctx: &eframe::egui::Context, c: crate::appearance::Colors) {
        use eframe::egui::RichText;
        let modal = crate::dialogs::sheet(ctx, "verification", c).show(ctx, |ui| {
            ui.set_width(520.);
            crate::dialogs::header(ui, 11, gettext!("Проверка устройства"), c);
            let mut action = None;
            match &self.stage {
                Stage::Finished(_) => return None,
                Stage::Invite(id) => {
                    ui.strong(gettext!("Запрос проверки с устройства {0}", id));
                    ui.label(gettext!(
                        "Принимайте запрос, только если сами начали проверку на другом устройстве."
                    ));
                }
                Stage::Waiting => {
                    ui.label(gettext!(
                        "Продолжите проверку по эмодзи на другом устройстве."
                    ));
                }
                Stage::Compare(device, symbols) => {
                    ui.label(
                        RichText::new(gettext!("Сравните с устройством {0}", device))
                            .size(17.)
                            .strong()
                            .color(c.ink),
                    );
                    ui.label(gettext!(
                        "Все семь эмодзи должны совпасть в том же порядке."
                    ));
                    let cols = if ui.available_width() >= 700. {
                        7
                    } else if ui.available_width() >= 396. {
                        4
                    } else {
                        3
                    };
                    let width = (ui.available_width()
                        - ui.spacing().item_spacing.x * (cols - 1) as f32)
                        / cols as f32;
                    for (line, row) in symbols.chunks(cols).enumerate() {
                        ui.horizontal_top(|ui| {
                            for (i, (symbol, name)) in row.iter().enumerate() {
                                ui.allocate_ui_with_layout(
                                    eframe::egui::vec2(width, 60.),
                                    eframe::egui::Layout::top_down(eframe::egui::Align::Center),
                                    |ui| {
                                        if let Some(uv) = cell(symbol) {
                                            let texture = atlas(ui.ctx());
                                            ui.add(
                                                eframe::egui::Image::new((
                                                    texture.id(),
                                                    eframe::egui::vec2(38., 38.),
                                                ))
                                                .uv(uv)
                                                .alt_text(*name),
                                            );
                                        } else {
                                            ui.label(RichText::new(*symbol).size(28.));
                                        }
                                        ui.label(format!("{} · {name}", line * cols + i + 1));
                                    },
                                );
                            }
                        });
                    }
                }
                Stage::Confirmed => {
                    ui.label(gettext!("Ждём подтверждения второго устройства…"));
                }
            }
            ui.add_space(5.);
            ui.add_enabled_ui(self.answer.is_some(), |ui| {
                ui.allocate_ui_with_layout(
                    eframe::egui::vec2(ui.available_width(), 36.),
                    eframe::egui::Layout::right_to_left(eframe::egui::Align::Center),
                    |ui| {
                        if matches!(self.stage, Stage::Invite(_))
                            && crate::dialogs::primary(ui, gettext!("Принять запрос"), true, c)
                        {
                            action = Some(Answer::Accept);
                        }
                        if matches!(self.stage, Stage::Compare(..)) {
                            if crate::dialogs::primary(ui, gettext!("Все 7 совпадают"), true, c)
                            {
                                action = Some(Answer::Match);
                            }
                            if ui
                                .button(RichText::new(gettext!("Не совпадают")).color(c.warning))
                                .clicked()
                            {
                                action = Some(Answer::Mismatch);
                            }
                        }
                        if ui
                            .add(
                                eframe::egui::Button::new(gettext!("Отменить проверку"))
                                    .frame(false),
                            )
                            .clicked()
                        {
                            action = Some(Answer::Cancel);
                        }
                    },
                );
            });
            action
        });
        let action = modal
            .inner
            .or_else(|| modal.should_close().then_some(Answer::Cancel));
        if let Some(a) = action {
            if let Some(tx) = self.answer.take() {
                let _ = tx.send(a);
            }
        }
    }
}
