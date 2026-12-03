// Linux build-selected guest module and OS notification hooks.
#pragma once
void dm_title_module_mapped(module_t *module);
void dm_title_notification_poll(void *guest_return_address);
void dm_platform_notify(unsigned message);
