#include <assert.h>
#include <obs/obs-nix-platform.h>
#include <obs/obs.h>
#include <obs/util/base.h>
#include <stdio.h>
#include <string.h>
#include <wayland-client.h>

static void log_stderr(int level, const char *fmt, va_list args, void *param) {
    (void)param;
    if (level <= LOG_WARNING) {
        vfprintf(stderr, fmt, args);
        fputc('\n', stderr);
    }
}

// The plugin presents buffers only on the libobs graphics thread.
static void probe(void *param) {
    obs_source_t *src = param;

    obs_enter_graphics();
    unsigned w = obs_source_get_width(src), h = obs_source_get_height(src);
    printf("%u %u ", w, h);
    if (w && h) {
        gs_texrender_t *tex = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
        gs_stagesurf_t *surf = gs_stagesurface_create(w, h, GS_RGBA);
        assert(gs_texrender_begin(tex, w, h));
        struct vec4 clear = {0};
        gs_clear(GS_CLEAR_COLOR, &clear, 0, 0);
        gs_ortho(0, w, 0, h, -100, 100);
        obs_source_video_render(src);
        gs_texrender_end(tex);
        gs_stage_texture(surf, gs_texrender_get_texture(tex));
        uint8_t *ptr;
        uint32_t stride;
        assert(gs_stagesurface_map(surf, &ptr, &stride));
        unsigned opaque = 0, partial = 0, zero = 0, hash = 0;
        for (unsigned y = 0; y < h; y++)
            for (unsigned x = 0; x < w; x++) {
                uint8_t *p = &ptr[y * stride + x * 4];
                if (p[3] == 0)
                    zero++;
                else if (p[3] == 255)
                    opaque++;
                else
                    partial++;
                uint32_t pixel;
                memcpy(&pixel, p, sizeof(pixel));
                hash = hash * 33u + pixel;
            }
        printf("%u %u %u %u", opaque, partial, zero, hash);
        gs_stagesurface_unmap(surf);
        gs_stagesurface_destroy(surf);
        gs_texrender_destroy(tex);
    }
    putchar('\n');
    fflush(stdout);
    obs_leave_graphics();
}

int main(int argc, char **argv) {
    assert(argc == 3);
    base_set_log_handler(log_stderr, NULL);
    struct wl_display *display = wl_display_connect(NULL);
    assert(display);
    obs_set_nix_platform(OBS_NIX_PLATFORM_WAYLAND);
    obs_set_nix_platform_display(display);
    assert(obs_startup("en-US", NULL, NULL));
    struct obs_video_info video = {.graphics_module = "libobs-opengl",
                                   .fps_num = 30,
                                   .fps_den = 1,
                                   .base_width = 768,
                                   .base_height = 1080,
                                   .output_width = 768,
                                   .output_height = 1080,
                                   .output_format = VIDEO_FORMAT_RGBA,
                                   .colorspace = VIDEO_CS_SRGB,
                                   .range = VIDEO_RANGE_FULL};
    assert(obs_reset_video(&video) == OBS_VIDEO_SUCCESS);
    obs_module_t *plugin;
    assert(obs_open_module(&plugin, argv[1], argv[2]) == MODULE_SUCCESS);
    assert(obs_init_module(plugin));
    obs_data_t *data = obs_data_create();
    obs_data_set_string(data, "target", "moeland");
    obs_source_t *src = obs_source_create("pipewire-video-source", "Probe", data, NULL);
    assert(src);
    obs_data_release(data);
    obs_set_output_source(0, src);
    while (getchar() != EOF) {
        obs_queue_task(OBS_TASK_GRAPHICS, probe, src, true);
    }
    obs_set_output_source(0, NULL);
    obs_source_release(src);
    obs_shutdown();
    wl_display_disconnect(display);
}
