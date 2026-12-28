// SPDX-License-Identifier: GPL-3.0-or-later
"use strict";
const gettext = key => translations[key] || key;
const $ = id => document.getElementById(id);
$("status").textContent = gettext("Подключение к приложению…");
$("sound").textContent = gettext("Включить звук");
$("mic").textContent = gettext("Выключить микрофон");
$("camera").textContent = gettext("Выключить камеру");
$("end").textContent = gettext("Завершить");
const statusText = text => $("status").textContent = text;
const socket = new WebSocket("ws://" + location.host + "/socket");
let token = location.hash.slice(1);
history.replaceState(null, "", "/");
socket.onopen = () => { socket.send(token); token = ""; };
const send = data => socket.send(JSON.stringify(data));
let pc, stream, frame, origin, timer, ended = false;
function finish(text) {
    if (ended) return;
    ended = true;
    clearTimeout(timer);
    frame?.remove();
    pc?.close();
    stream?.getTracks().forEach(track => track.stop());
    socket.close();
    $("avatar").hidden = false;
    $("local").srcObject = $("remote").srcObject = null;
    document.querySelector("footer").hidden = true;
    document.querySelectorAll("button").forEach(button => button.hidden = true);
    statusText(text);
}
socket.onclose = () => finish(gettext("Звонок завершён. Вкладку можно закрыть."));
socket.onerror = () => finish(gettext("Нет связи с TMTX. Откройте звонок из чата."));
addEventListener("pagehide", () => finish(gettext("Звонок завершён.")));
$("end").onclick = () => {
    if (frame) {
        frame.contentWindow.postMessage({api:"toWidget", action:"im.vector.hangup",
            widgetId:frame.name, requestId:crypto.randomUUID(), data:{}}, origin);
        timer = setTimeout(() => finish(gettext("Звонок завершён.")), 3000);
    } else {
        if (socket.readyState === WebSocket.OPEN) send({type:"bye"});
        finish(gettext("Звонок завершён."));
    }
};

function widget(config) {
    statusText("MatrixRTC · Element Call");
    origin = new URL(config.widget).origin;
    frame = document.createElement("iframe");
    frame.name = config.id;
    frame.title = "Element Call";
    frame.allow = "microphone; camera; autoplay; display-capture; fullscreen";
    frame.referrerPolicy = "no-referrer";
    addEventListener("message", e => {
        if (ended || e.origin !== origin || e.source !== frame.contentWindow) return;
        const v = e.data;
        if (!v || v.widgetId !== config.id || !["fromWidget","toWidget"].includes(v.api)) return;
        if (v.action === "content_loaded") clearTimeout(timer);
        send(v);
    });
    timer = setTimeout(() => finish(gettext("Element Call не ответил. Проверьте адрес виджета и сеть.")), 45000);
    frame.src = config.widget;
    document.querySelector("main").append(frame);
}

function toggle(id, track, off, on) {
    if (!track) return;
    const button = $(id);
    button.hidden = false;
    button.onclick = () => {
        track.enabled = !track.enabled;
        button.textContent = track.enabled ? off : on;
        button.setAttribute("aria-pressed", String(!track.enabled));
    };
}

async function classic(config) {
    statusText(config.video ? gettext("Разрешите доступ к микрофону и камере") : gettext("Разрешите доступ к микрофону"));
    const media = await navigator.mediaDevices.getUserMedia({audio:true, video:config.video});
    if (ended) {media.getTracks().forEach(t => t.stop()); return;}
    stream = media;
    toggle("mic", stream.getAudioTracks()[0], gettext("Выключить микрофон"), gettext("Включить микрофон"));
    toggle("camera", stream.getVideoTracks()[0], gettext("Выключить камеру"), gettext("Включить камеру"));
    if (config.video) $("local").srcObject = stream;
    pc = new RTCPeerConnection({iceServers:config.ice});
    const remote = new MediaStream();
    $("remote").srcObject = remote;
    pc.ontrack = ({track}) => {
        remote.addTrack(track);
        if (track.kind === "video") $("avatar").hidden = true;
        $("remote").play().catch(() => { if (!ended) $("sound").hidden = false; });
    };
    $("sound").onclick = async () => { await $("remote").play(); $("sound").hidden = true; };
    pc.onconnectionstatechange = () => {
        if (ended) return;
        if (pc.connectionState === "connected") {
            clearTimeout(timer);
            statusText(gettext("Element Classic · Соединение установлено"));
        } else if (pc.connectionState === "failed") {
            finish(gettext("Нет соединения с собеседником. Проверьте TURN на сервере Matrix."));
        } else if (pc.connectionState === "disconnected") {
            statusText(gettext("Восстанавливаем соединение…"));
            clearTimeout(timer);
            timer = setTimeout(() => finish(gettext("Связь прервалась.")), 25000);
        }
    };
    let pending = [], ready = false;
    function flush() {
        if (ready && pending.length && !ended) send({type:"ice", candidates:pending.splice(0)});
    }
    pc.onicecandidate = ({candidate}) => {
        pending.push(candidate ? candidate.toJSON() : {candidate:""});
        setTimeout(flush, 150);
    };
    for (const track of stream.getTracks()) pc.addTrack(track, stream);
    if (config.offer) await pc.setRemoteDescription(config.offer);
    const description = config.offer ? await pc.createAnswer() : await pc.createOffer();
    await pc.setLocalDescription(description);
    send({type:description.type, sdp:pc.localDescription.sdp});
    ready = true;
    flush();
    statusText(config.offer ? gettext("Соединяем…") : gettext("Ждём ответа…"));
    timer = setTimeout(() => finish(gettext("Время соединения истекло.")), 90000);
}

// Serialize SDP and ICE even when the browser is still asking for permission.
let messages = Promise.resolve();
socket.onmessage = ({data}) => {
    messages = messages.then(async () => {
        if (ended) return;
        const msg = JSON.parse(data);
        if (frame) frame.contentWindow.postMessage(msg, origin);
        else if (msg.widget) widget(msg);
        else if (msg.classic) await classic(msg);
        else if (msg.answer) await pc.setRemoteDescription(msg.answer);
        else if (msg.candidates) {
            for (const c of msg.candidates) {
                try { await pc.addIceCandidate(c.candidate ? c : null); }
                catch { /* An unsupported candidate need not terminate the call. */ }
            }
        }
    }).catch(e => finish(["NotAllowedError","NotFoundError","NotReadableError"].includes(e.name)
        ? gettext("Проверьте доступ браузера к микрофону и камере.")
        : gettext("Не удалось установить соединение.")));
};
