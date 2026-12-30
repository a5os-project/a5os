// Build twice, as a stand-in for libcef and as its client. Exercise the
// packaged interposer without a graphical session or a Spotify installation.
#include "cef146.h"
#include <assert.h>
#include <stdlib.h>

#ifdef CLIENT
int main(void) {
    cef_window_delegate_t delegate = {0};
    delegate.base.base.base.size = sizeof(delegate) - !!getenv("SMALL");
    cef_window_create_top_level(&delegate);
    int expected = !!getenv("ACCEPT");
    assert(!!delegate.is_frameless == expected);
    assert(!!delegate.base.base.on_child_view_changed == expected);
    assert(!!delegate.on_window_bounds_changed == expected);
    assert(!!delegate.on_window_fullscreen_transition == expected);
}
#else
int cef_api_version(void) {
    return getenv("OTHER_VERSION") ? 12345 : CEF_API_VERSION;
}

const char *cef_api_hash(int version, int entry) {
    assert(!getenv("OTHER_VERSION") && version == CEF_API_VERSION);
    assert(entry == 0); // Never require an exact build commit.
    return getenv("API");
}

cef_window_t *cef_window_create_top_level(cef_window_delegate_t *delegate) {
    return NULL;
}

// These functions must be available before changing any callbacks.
#ifndef MISSING
cef_image_t *cef_image_create(void) { abort(); }
#endif
cef_label_button_t *cef_label_button_create(cef_button_delegate_t *d, const cef_string_t *s) { abort(); }
cef_panel_t *cef_panel_create(cef_panel_delegate_t *d) { abort(); }
int cef_post_task(cef_thread_id_t thread, cef_task_t *task) { abort(); }
int cef_string_utf8_to_utf16(const char *s, size_t n, cef_string_t *out) { abort(); }
void cef_string_utf16_clear(cef_string_t *s) { abort(); }
void cef_string_userfree_utf16_free(cef_string_t *s) { abort(); }
#endif
