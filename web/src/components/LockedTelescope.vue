<script setup lang="ts">
/** The telescope row without a Pro licence: where GoTo would be, locked. It asks the server nothing. */
import {HELP_TEXTS} from '../constants'
import {BaseInfoIcon, BaseProLock} from './ui'
</script>

<template>
  <div class="locked-telescope" data-test="telescope-locked">
    <h3 class="eyebrow">Telescope <BaseInfoIcon :message="HELP_TEXTS.telescope_goto_pro"/></h3>
    <button class="btn btn-sm" disabled>
      Connect telescope
      <BaseProLock feature="GoTo"/>
    </button>
  </div>
</template>

<style scoped>
.locked-telescope {
  display: flex;
  flex-direction: column;
  gap: 0.375rem;
}
</style>
