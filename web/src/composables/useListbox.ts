import {computed, nextTick, ref, useId, watch} from 'vue'
import type {Ref} from 'vue'

export interface ListboxOptions<T> {
    items: () => readonly T[]
    /** Whether the list shows; an arrow key opens it. */
    open: Ref<boolean>
    /** What makes an item the same one in a changed list. */
    keyOf: (item: T) => string
    /** Listed but not selectable. */
    disabled?: (item: T) => boolean
    choose: (item: T) => void
}

/**
 * The keyboard and the ARIA of a list under a text field, which keeps the focus: arrows move
 * a highlight past disabled items and wrap round, Enter chooses it. `aria-activedescendant`
 * is the highlight; which option is the current value is the component's to say.
 */
export function useListbox<T>({items, open, keyOf, disabled = () => false, choose}: ListboxOptions<T>) {
    const listId = useId()
    const active = ref(-1)
    const optionId = (index: number) => `${listId}-${index}`

    /** With nothing highlighted, Down starts at the first enabled item and Up at the last. */
    function move(step: 1 | -1) {
        const list = items()
        const count = list.length
        if (!count) return
        open.value = true
        const from = active.value >= 0 ? active.value : step === 1 ? -1 : count
        for (let i = 1; i <= count; i++) {
            const next = (from + step * i + count) % count
            if (disabled(list[next])) continue
            active.value = next
            void nextTick(() => document.getElementById(optionId(next))?.scrollIntoView({block: 'nearest'}))
            return
        }
    }

    function pick(index: number) {
        const item = items()[index]
        if (item !== undefined && !disabled(item)) choose(item)
    }

    /** Takes a key of the field's; `false` when it means nothing to the list. */
    function handleKey(event: KeyboardEvent): boolean {
        switch (event.key) {
            case 'ArrowDown':
            case 'ArrowUp':
                event.preventDefault()
                move(event.key === 'ArrowDown' ? 1 : -1)
                return true
            case 'Enter':
                // Enter ends an input method's composition before it means anything here.
                if (event.isComposing) return true
                if (active.value < 0) return false
                event.preventDefault()
                pick(active.value)
                return true
            default:
                return false
        }
    }

    function dropHighlight() {
        active.value = -1
    }

    watch(open, (isOpen) => {
        if (!isOpen) dropHighlight()
    }, {flush: 'sync'})

    /** Keeps the highlight on the same item when the list changes, or drops it if gone or disabled. */
    watch(items, (list, previous) => {
        const before = previous[active.value]
        active.value = before === undefined
            ? -1
            : list.findIndex((item) => keyOf(item) === keyOf(before) && !disabled(item))
    })

    /** For the text field. */
    const fieldAttrs = computed(() => ({
        role: 'combobox',
        autocomplete: 'off',
        'aria-expanded': open.value && items().length > 0,
        'aria-controls': listId,
        'aria-activedescendant': active.value >= 0 ? optionId(active.value) : undefined,
    }))

    /** For the option at `index`. */
    function optionAttrs(index: number) {
        return {
            id: optionId(index),
            role: 'option',
            class: {active: index === active.value, disabled: disabled(items()[index])},
        }
    }

    return {listId, active, pick, handleKey, dropHighlight, fieldAttrs, optionAttrs}
}
