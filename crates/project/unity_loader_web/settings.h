#pragma once
#include <stdbool.h>
#include <stdint.h>
enum {
  SOUTH,
  EAST,
  WEST,
  NORTH,
  START,
  SELECT,
  L1,
  R1,
  UP,
  DOWN,
  LEFT,
  RIGHT,
  BUTTONS
};
enum { ASPECT, STRETCH, CROP, ORIGINAL };
enum { NONE = 0, MOUSE = 256, SECONDARY, CLICK, POINTER };
typedef struct {
  int code, x, y;
} Action;
typedef struct {
  Action buttons[BUTTONS];
  int width, height, mode, nearest, fps, mouse_start;
} Settings;
typedef struct {
  int x, y, w, h;
} Rect;
typedef struct { int x, y, visible; } Cursor;
bool refresh(Settings *s);
Rect viewport(Settings s, int w, int h);
int64_t now_ns(void);
void pace(int fps);
