// Synchronous Linux input inventory. All failures return negative errno.
#pragma once
// Lexical event order. Each string is valid until the callback returns.
int rd_events(void (*visit)(const char *event, const char *input_id,
                            const char *name, void *user), void *user);
// Returns an owned O_NONBLOCK reader after checking the parent input identity.
int rd_event_open(const char *event, const char *input_id);
