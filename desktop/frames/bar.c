// A native Views header for applications using the legacy CEF frame. CEF owns the
// widgets, hit testing, accessibility and all Wayland window operations.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <string.h>
#include <stdlib.h>
#include <uchar.h>
#ifdef A5OS_FULL_SDK
#include "sdk.h"
#else
#include "cef146.h"
#endif
#include "symbols.h"

#define TEXT(s) (&(cef_string_t){(char16_t *)u##s, sizeof(u##s) / 2 - 1, NULL})
enum { EDGE = 12, WIDTH = 34, BAR = 5010, MINIMIZE, MAXIMIZE, CLOSE };
enum symbol { MINUS, SQUARE, RESTORE, CROSS };

// CEF passes ownership of one reference across its C API for each object
// argument or result. Self is borrowed. Both delegates below are static.
static void release(void *object) {
    cef_base_ref_counted_t *base = object;
    if (base)
        base->release(base);
}

static void retain_static(cef_base_ref_counted_t *self) {}
static int never(cef_base_ref_counted_t *self) { return 0; }
static int always(cef_base_ref_counted_t *self) { return 1; }
#define STATIC_BASE(type) {sizeof(type), retain_static, never, never, always}

static void icon(cef_label_button_t *button, enum symbol which) {
    const cef_string_t *names[] = {TEXT("Minimize"), TEXT("Maximize"), TEXT("Restore"), TEXT("Close")};
    button->base.set_accessible_name(&button->base, names[which]);
    button->base.set_tooltip_text(&button->base, names[which]);
    for (int state = 0; state < 3; state++) {
        cef_image_t *image = cef_image_create();
        for (int scale = 1; scale <= 2; scale++) {
            int i = which * 6 + state * 2 + scale - 1;
            image->add_png(image, scale, symbols[i].data, symbols[i].length);
        }
        button->set_image(button, state, image);
    }
}

static void press(cef_button_delegate_t *delegate, cef_button_t *button) {
    cef_view_t *view = &button->base;
    cef_window_t *window = view->get_window(view);
    int id = view->get_id(view);
    release(button);
    if (!window)
        return;
    if (id == CLOSE)
        window->close(window);
    else if (id == MINIMIZE)
        window->minimize(window);
    else if (id == MAXIMIZE) {
        if (window->is_maximized(window))
            window->restore(window);
        else
            window->maximize(window);
    }
    release(window);
}

// CEF resets the background when attaching a view or changing themes.
static void paint_bar(cef_view_delegate_t *delegate, cef_view_t *view) {
    view->set_background_color(view, 0xff1e1e27);
    release(view);
}

static cef_panel_delegate_t panel = {
    .base.base = STATIC_BASE(cef_panel_delegate_t),
    .base.on_theme_changed = paint_bar,
};

static cef_button_delegate_t buttons = {
    .base.on_theme_changed = paint_bar,
    .base.base = STATIC_BASE(cef_button_delegate_t),
    .on_button_pressed = press,
};

// Only Spotify has a menu overlay centered at y=32. A normal window can
// use the whole left side as a drag handle.
static int installed, maximized, custom_frame;
static int height = 46, top, menu;
static __typeof__(((cef_window_delegate_t *)0)->is_frameless) client_frameless;

static void item(cef_panel_t *row, int id, int width, const cef_string_t *text) {
    cef_label_button_t *label = cef_label_button_create(&buttons, text);
    cef_view_t *view = &label->base.base;
    view->set_id(view, id);
    view->set_focusable(view, 0);
    label->base.set_ink_drop_enabled(&label->base, 0);
    if (id) {
        enum symbol glyph = id == MINIMIZE ? MINUS : id == CLOSE ? CROSS : SQUARE;
        icon(label, glyph == SQUARE && maximized ? RESTORE : glyph);
    } else {
        // The caption and its balancing spacer must not consume pointer events.
        view->set_enabled(view, 0);
        label->set_text_color(label, CEF_BUTTON_STATE_DISABLED, 0xfff7f7fa);
        label->set_font_list(label, TEXT("Geist, Semi-Bold 14px"));
        label->set_horizontal_alignment(label, CEF_HORIZONTAL_ALIGNMENT_CENTER);
    }
    cef_size_t size = {width, height - top};
    label->set_minimum_size(label, &size);
    if (width)
        label->set_maximum_size(label, &size);
    row->add_child_view(row, view);
}

static __typeof__(((cef_window_delegate_t *)0)->on_window_bounds_changed) bounds_changed;
static __typeof__(((cef_window_delegate_t *)0)->on_window_fullscreen_transition) fullscreen_changed;

static void regions(cef_window_t *window, int width) {
    cef_draggable_region_t drag = {{menu, 0, width - menu - 3 * WIDTH - EDGE, height}, 1};
    if (window->is_fullscreen(window) || drag.bounds.width <= 0)
        window->set_draggable_regions(window, 0, NULL);
    else
        window->set_draggable_regions(window, 1, &drag);
}

static void resize(cef_window_delegate_t *self, cef_window_t *window, const cef_rect_t *rect) {
    if (installed) {
        regions(window, rect->width);
        int state = window->is_maximized(window);
        if (state != maximized) {
            maximized = state;
            cef_view_t *root = &window->base.base;
            cef_view_t *view = root->get_view_for_id(root, MAXIMIZE);
            if (view) {
                cef_button_t *button = view->as_button(view);
                cef_label_button_t *label = button->as_label_button(button);
                icon(label, state ? RESTORE : SQUARE);
                release(label);
                release(button);
                release(view);
            }
        }
    }
    // Forward last, as the original callback consumes the window reference.
    if (bounds_changed)
        bounds_changed(self, window, rect);
    else
        release(window);
}

static void fullscreen(cef_window_delegate_t *self, cef_window_t *window, int completed) {
    if (installed && completed) {
        cef_view_t *root = &window->base.base;
        cef_view_t *bar = root->get_view_for_id(root, BAR);
        if (bar) {
            bar->set_visible(bar, !window->is_fullscreen(window));
            window->base.layout(&window->base);
            regions(window, root->get_size(root).width);
            release(bar);
        }
    }
    if (fullscreen_changed)
        fullscreen_changed(self, window, completed);
    else
        release(window);
}

static cef_window_t *pending;
static __typeof__(((cef_view_delegate_t *)0)->on_child_view_changed) child_changed;

static void install(cef_task_t *task) {
    cef_window_t *window = pending;
    pending = NULL;
    if (window->is_closed(window) || custom_frame || !window->base.get_child_view_count(&window->base)) {
        release(window);
        return;
    }
    // Adding our row also triggers the child callback.
    installed = 1;
    cef_panel_t *root = &window->base;
    cef_box_layout_settings_t column = {
        .size = sizeof(column), .cross_axis_alignment = CEF_AXIS_ALIGNMENT_STRETCH, .default_flex = 1,
    };
    cef_box_layout_t *layout = root->set_to_box_layout(root, &column);
    cef_panel_t *bar = cef_panel_create(&panel);
    bar->base.set_id(&bar->base, BAR);
    cef_box_layout_settings_t row = {
        .size = sizeof(row), .horizontal = 1, .cross_axis_alignment = CEF_AXIS_ALIGNMENT_CENTER,
        .inside_border_insets = {.top = top, .left = EDGE, .right = EDGE},
    };
    cef_box_layout_t *line = bar->set_to_box_layout(bar, &row);
    maximized = window->is_maximized(window);
    item(bar, 0, 3 * WIDTH, TEXT(""));
    cef_string_userfree_t title = window->get_title(window);
    cef_string_t fallback = {0};
    const char *app = getenv("FLATPAK_ID");
    if ((!title || !title->length) && app) {
        const char *dot = strrchr(app, '.');
        const char *name = menu ? "Spotify" : dot ? dot + 1 : app;
        cef_string_utf8_to_utf16(name, strlen(name), &fallback);
    }
    item(bar, 0, 0, title && title->length ? title : &fallback);
    cef_string_clear(&fallback);
    if (title)
        cef_string_userfree_free(title);
    item(bar, MINIMIZE, WIDTH, TEXT(""));
    item(bar, MAXIMIZE, WIDTH, TEXT(""));
    item(bar, CLOSE, WIDTH, TEXT(""));
    line->set_flex_for_view(line, bar->get_child_view_at(bar, 1), 1);
    release(line);
    root->add_child_view_at(root, &bar->base, 0);
    layout->set_flex_for_view(layout, root->get_child_view_at(root, 0), 0);
    release(layout);
    root->layout(root);
    regions(window, root->base.get_size(&root->base).width);
    release(window);
}

static cef_task_t task = {.base = STATIC_BASE(cef_task_t), .execute = install};

// Some clients attach content after the first event loop turn on cold
// startup. Queue layout from the child notification, never mutate the tree
// in the notification itself. Only one task may hold a window reference.
static void content(cef_view_delegate_t *self, cef_view_t *view, int added, cef_view_t *child) {
    if (added && !installed && !pending && !custom_frame) {
        pending = view->get_window(view);
        if (pending && !cef_post_task(TID_UI, &task)) {
            release(pending);
            pending = NULL;
        }
    }
    if (child_changed)
        child_changed(self, view, added, child);
    else {
        release(child);
        release(view);
    }
}

static int frameless(cef_window_delegate_t *self, cef_window_t *window) {
    // Preserve the application's own frame and pointer regions if it
    // requested a frameless window. The client callback owns this reference.
    if (client_frameless)
        custom_frame = client_frameless(self, window);
    else
        release(window);
    return 1;
}

// A Flatpak can start helper processes without CEF, or ship a new engine.
// Missing symbols must not prevent the loader from starting either one.
#pragma weak cef_api_version
#pragma weak cef_api_hash
#pragma weak cef_image_create
#pragma weak cef_label_button_create
#pragma weak cef_panel_create
#pragma weak cef_post_task
#pragma weak cef_string_utf8_to_utf16
#pragma weak cef_string_utf16_clear
#pragma weak cef_string_userfree_utf16_free

static int compatible(void) {
    // The client chooses its API at initialization. Never configure a
    // different version here. Entry 0 describes the C ABI across builds.
    if (!cef_api_version || !cef_api_hash || cef_api_version() != CEF_API_VERSION)
        return 0;
    const char *hash = cef_api_hash(CEF_API_VERSION, 0);
    return hash && !strcmp(hash, CEF_API_HASH_PLATFORM) && cef_image_create &&
           cef_label_button_create && cef_panel_create && cef_post_task &&
           cef_string_utf8_to_utf16 && cef_string_utf16_clear && cef_string_userfree_utf16_free;
}

cef_window_t *cef_window_create_top_level(cef_window_delegate_t *delegate) {
    __typeof__(&cef_window_create_top_level) create = dlsym(RTLD_NEXT, "cef_window_create_top_level");
    static int started;
    // Leave secondary windows, popups and incompatible CEF interfaces alone.
    if (!create)
        return NULL;
    if (started || !delegate || delegate->base.base.base.size != sizeof(*delegate) ||
        !compatible())
        return create(delegate);
    started = 1;
    const char *app = getenv("FLATPAK_ID");
    if (app && strcmp(app, "com.spotify.Client") == 0) {
        height = 60;
        top = 4;
        menu = 66;
    }
    child_changed = delegate->base.base.on_child_view_changed;
    delegate->base.base.on_child_view_changed = content;
    client_frameless = delegate->is_frameless;
    bounds_changed = delegate->on_window_bounds_changed;
    fullscreen_changed = delegate->on_window_fullscreen_transition;
    delegate->is_frameless = frameless;
    delegate->on_window_bounds_changed = resize;
    delegate->on_window_fullscreen_transition = fullscreen;
    return create(delegate);
}
