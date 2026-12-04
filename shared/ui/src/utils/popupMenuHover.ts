import type { PopupInputRect, PopupPointer } from "../types.ts";

export function popupMenuHoveredIndex(pointer: PopupPointer | null, rows: readonly PopupInputRect[], enabled: boolean): number {
  if (!enabled || !pointer?.inside_window || !Number.isFinite(pointer.x) || !Number.isFinite(pointer.y)) return -1;
  return rows.findIndex(row => pointer.x >= row.left && pointer.x < row.left + row.width
    && pointer.y >= row.top && pointer.y < row.top + row.height);
}
