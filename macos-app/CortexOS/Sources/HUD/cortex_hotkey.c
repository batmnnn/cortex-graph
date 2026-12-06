#include "cortex_hotkey.h"

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
#include <Carbon/Carbon.h>

static EventHandlerRef g_handler = NULL;
static cortex_hotkey_callback g_callback = NULL;
static void *g_context = NULL;
static EventHotKeyRef g_refs[8];
static int g_ref_count = 0;

static OSStatus cortex_carbon_handler(EventHandlerCallRef next, EventRef event, void *user) {
    (void)next;
    (void)user;
    EventHotKeyID hotKeyID;
    OSStatus status = GetEventParameter(
        event,
        kEventParamDirectObject,
        typeEventHotKeyID,
        NULL,
        sizeof(hotKeyID),
        NULL,
        &hotKeyID
    );
    if (status == noErr && g_callback != NULL) {
        g_callback(hotKeyID.id, g_context);
    }
    return noErr;
}

int cortex_hotkey_install(cortex_hotkey_callback callback, void *context) {
    g_callback = callback;
    g_context = context;
    if (g_handler != NULL) {
        return 0;
    }
    EventTypeSpec spec;
    spec.eventClass = kEventClassKeyboard;
    spec.eventKind = kEventHotKeyPressed;
    OSStatus status = InstallEventHandler(
        GetApplicationEventTarget(),
        cortex_carbon_handler,
        1,
        &spec,
        NULL,
        &g_handler
    );
    return (int)status;
}

int cortex_hotkey_register(uint32_t key_code, uint32_t modifiers, uint32_t hotkey_id) {
    if (g_ref_count >= 8) {
        return -1;
    }
    EventHotKeyID ident;
    ident.signature = 'CXTK';
    ident.id = hotkey_id;
    EventHotKeyRef ref = NULL;
    OSStatus status = RegisterEventHotKey(
        key_code,
        modifiers,
        ident,
        GetApplicationEventTarget(),
        0,
        &ref
    );
    if (status != noErr) {
        return (int)status;
    }
    g_refs[g_ref_count++] = ref;
    return 0;
}

void cortex_hotkey_shutdown(void) {
    for (int index = 0; index < g_ref_count; index++) {
        if (g_refs[index] != NULL) {
            UnregisterEventHotKey(g_refs[index]);
            g_refs[index] = NULL;
        }
    }
    g_ref_count = 0;
    if (g_handler != NULL) {
        RemoveEventHandler(g_handler);
        g_handler = NULL;
    }
    g_callback = NULL;
    g_context = NULL;
}

#pragma clang diagnostic pop
