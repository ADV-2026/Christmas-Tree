/*
 * christmas_tree.h - Fractal Christmas tree renderer (christmas_tree.dll)
 *
 * Calling convention: C (cdecl). In LabVIEW's Call Library Function Node
 * choose "C", not "stdcall (WINAPI)".
 *
 * Pixel format: one int32 per pixel, 0x00RRGGBB, row-major, row 0 = top.
 * In LabVIEW: a 2D I32 array of [height rows] x [width columns], passed as
 * "Array Data Pointer". It can be wired directly as the image data of
 * "Draw Unflattened Pixmap.vi" (24-bit) into a Picture control.
 *
 * Thread safety: all calls are serialized internally (a mutex), so the node
 * may run "in any thread".
 */
#ifndef CHRISTMAS_TREE_H
#define CHRISTMAS_TREE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Return codes */
#define CT_OK             0
#define CT_ERR_SIZE      -1   /* width or height outside 1..8192            */
#define CT_ERR_BUFFER    -2   /* pixels == NULL or len < width * height      */
#define CT_ERR_INTERNAL  -3   /* unexpected internal error                   */

/* Flags for ct_render_ex */
#define CT_FLAG_SNOW      1   /* falling snow                                */
#define CT_FLAG_TWINKLE   2   /* twinkling fairy lights and star             */

/*
 * Render a fully grown, decorated tree with falling snow and twinkling lights.
 *
 *   width, height  image size in pixels (1..8192)
 *   seed           tree shape; the same seed always gives the same tree
 *   frame          frame index; snow and lights animate at 30 frames/second
 *   pixels         caller-allocated buffer of at least width*height int32
 *   len            number of int32 elements in pixels
 *
 * The tree itself is cached between calls: when only `frame` changes a call
 * takes a few milliseconds; a new seed, size or growth re-renders the tree.
 */
int32_t ct_render(int32_t width, int32_t height, uint32_t seed, int32_t frame,
                  int32_t *pixels, int32_t len);

/*
 * Extended version.
 *
 *   growth_percent  grow animation state 0.0 .. 100.0
 *                   (trunk -> branches -> ornaments -> lights -> star at 90 %)
 *   fps             frames per second used to convert frame to time (<= 0: 30)
 *   flags           CT_FLAG_SNOW | CT_FLAG_TWINKLE (3 = both, 0 = still image)
 */
int32_t ct_render_ex(int32_t width, int32_t height, uint32_t seed, int32_t frame,
                     double growth_percent, double fps, uint32_t flags,
                     int32_t *pixels, int32_t len);

/* Library version as 0xMMmmpp, e.g. 0x000100 = 0.1.0 */
int32_t ct_version(void);

#ifdef __cplusplus
}
#endif

#endif /* CHRISTMAS_TREE_H */
