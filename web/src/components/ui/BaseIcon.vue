<script lang="ts">
/** One element of an icon: its SVG tag and attributes. */
type IconShape = readonly [tag: string, attrs: Record<string, string | number>]

/** The line icons more than one place draws, by name. */
export const ICON_SHAPES = {
  camera: [
    ['path', {d: 'M23 19a2 2 0 01-2 2H3a2 2 0 01-2-2V8a2 2 0 012-2h4l2-3h6l2 3h4a2 2 0 012 2z'}],
    ['circle', {cx: 12, cy: 13, r: 4}],
  ],
  check: [['path', {d: 'M20 6L9 17l-5-5'}]],
  stop: [['circle', {cx: 12, cy: 12, r: 10}], ['path', {d: 'M9 9h6v6H9z'}]],
  cross: [['circle', {cx: 12, cy: 12, r: 10}], ['path', {d: 'M15 9l-6 6M9 9l6 6'}]],
  alert: [['circle', {cx: 12, cy: 12, r: 10}], ['path', {d: 'M12 8v4M12 16h.01'}]],
  blocked: [['circle', {cx: 12, cy: 12, r: 10}], ['path', {d: 'M12 8v5M12 16h.01'}]],
  info: [['circle', {cx: 12, cy: 12, r: 10}], ['path', {d: 'M12 16v-4'}], ['path', {d: 'M12 8h.01'}]],
  warning: [
    ['path', {d: 'M10.29 3.86L1.82 18a2 2 0 001.71 3h16.94a2 2 0 001.71-3L13.71 3.86a2 2 0 00-3.42 0z'}],
    ['path', {d: 'M12 9v4M12 17h.01'}],
  ],
  resume: [['path', {d: 'M20 12a8 8 0 11-2.34-5.66'}], ['path', {d: 'M20 4v4h-4'}]],
  frames: [
    ['rect', {x: 3, y: 3, width: 18, height: 18, rx: 2, ry: 2}],
    ['circle', {cx: 8.5, cy: 8.5, r: 1.5}],
    ['polyline', {points: '21,15 16,10 5,21'}],
  ],
  dropped: [['path', {d: 'M12 2v6l-2 2M12 22v-6l2-2M2 12h6l2 2M22 12h-6l-2-2'}]],
  help: [
    ['circle', {cx: 12, cy: 12, r: 10}],
    ['path', {d: 'M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3'}],
    ['path', {d: 'M12 17h.01'}],
  ],
  chevron: [['path', {d: 'M6 9l6 6 6-6'}]],
  fullscreen: [['path', {d: 'M15 3h6v6M9 21H3v-6M21 15v6h-6M3 9V3h6'}]],
  exitFullscreen: [['path', {d: 'M4 14h6v6M20 10h-6V4M14 10l7-7M10 14l-7 7'}]],
} satisfies Record<string, readonly IconShape[]>

export type IconName = keyof typeof ICON_SHAPES
</script>

<script setup lang="ts">
withDefaults(defineProps<{
  name: IconName
  /** Its side, in pixels. */
  size?: number
  strokeWidth?: number
  /** Rounds the line's ends and corners. */
  round?: boolean
  /** Names it to a screen reader; without one it only decorates the text beside it. */
  label?: string | undefined
}>(), {
  size: 14,
  strokeWidth: 2,
  round: false,
  label: undefined,
})
</script>

<template>
  <svg
      viewBox="0 0 24 24"
      :width="size"
      :height="size"
      fill="none"
      stroke="currentColor"
      :stroke-width="strokeWidth"
      :stroke-linecap="round ? 'round' : undefined"
      :stroke-linejoin="round ? 'round' : undefined"
      :role="label ? 'img' : undefined"
      :aria-label="label"
      :aria-hidden="label ? undefined : true"
  >
    <component :is="tag" v-for="([tag, attrs], i) in ICON_SHAPES[name]" :key="i" v-bind="attrs"/>
  </svg>
</template>
