#pragma once
#include <stdint.h>

typedef void (*cortex_hotkey_callback)(uint32_t hotkey_id, void *context);

int cortex_hotkey_install(cortex_hotkey_callback callback, void *context);
int cortex_hotkey_register(uint32_t key_code, uint32_t modifiers, uint32_t hotkey_id);
void cortex_hotkey_shutdown(void);
