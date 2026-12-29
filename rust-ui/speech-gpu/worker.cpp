// SPDX-License-Identifier: GPL-3.0-or-later
// One request per process. Vulkan loader/driver failures must not kill the UI.
#include "ggml-vulkan.h"
#include "whisper.h"
#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>
#include <thread>
#include <vector>
#ifdef _WIN32
#include <io.h>
#include <fcntl.h>
#include <windows.h>
#else
#include <sys/resource.h>
#endif

int main(int argc, char **argv) {
#ifdef _WIN32
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    _setmode(_fileno(stdin), _O_BINARY);
    _setmode(_fileno(stdout), _O_BINARY);
#else
    const rlimit limit = {0, 0};
    setrlimit(RLIMIT_CORE, &limit);
#endif
    if (argc != 2) return 1;
    // The pinned Vulkan backend skips CPU devices during automatic discovery.
    if (ggml_backend_vk_get_device_count() <= 0) return 2;
    if (!std::strcmp(argv[1], "--probe")) {
        char name[256] = {};
        ggml_backend_vk_get_device_description(0, name, sizeof(name));
        std::puts(name);
        return 0;
    }
    if (std::strcmp(argv[1], "auto") && whisper_lang_id(argv[1]) < 0) return 1;

    // Little-endian x86_64. Model bytes are already checked by the client.
    uint32_t header[2];
    if (std::fread(header, sizeof(header), 1, stdin) != 1 ||
        header[0] == 0 || header[0] > 512u * 1024 * 1024 ||
        header[1] == 0 || header[1] > 900 * 16000) return 1;
    std::vector<unsigned char> model(header[0]);
    std::vector<float> audio(header[1]);
    if (std::fread(model.data(), 1, model.size(), stdin) != model.size() ||
        std::fread(audio.data(), sizeof(float), audio.size(), stdin) != audio.size()) return 1;

    auto options = whisper_context_default_params();
    options.use_gpu = true;
    std::unique_ptr<whisper_context, decltype(&whisper_free)> context(
        whisper_init_from_buffer_with_params(model.data(), model.size(), options), whisper_free);
    if (!context) return 3;
    std::vector<unsigned char>().swap(model);
    auto params = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    params.greedy.best_of = 1;
    params.language = argv[1];
    params.suppress_nst = true;
    params.no_context = true;
    params.n_threads = std::clamp(std::thread::hardware_concurrency(), 1u, 4u);
    params.print_progress = params.print_realtime = params.print_timestamps = params.print_special = false;
    if (whisper_full(context.get(), params, audio.data(), int(audio.size())) != 0) return 3;
    std::string text;
    for (int i = 0; i < whisper_full_n_segments(context.get()); ++i) {
        const std::string part = whisper_full_get_segment_text(context.get(), i);
        const auto start = part.find_first_not_of(" \t\r\n");
        if (start == std::string::npos) continue;
        if (!text.empty()) text += ' ';
        text += part.substr(start, part.find_last_not_of(" \t\r\n") - start + 1);
    }
    if (text.empty()) return 4;
    return std::fwrite(text.data(), 1, text.size(), stdout) == text.size() ? 0 : 1;
}
