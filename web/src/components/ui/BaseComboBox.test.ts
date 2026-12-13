import {flushPromises, mount} from '@vue/test-utils'
import BaseComboBox from './BaseComboBox.vue'
import type {ComboOption} from './BaseComboBox.vue'

const OPTIONS: ComboOption[] = [
    {id: 'auto', label: 'Automatic'},
    {id: 'busy', label: 'busy.lan:7624', detail: 'no driver running', disabled: true},
    {id: 'off', label: 'Off'},
]

function mountBox(props: Partial<{display: string; editValue: string; options: ComboOption[]; selected: string}> = {}) {
    return mount(BaseComboBox, {
        props: {label: 'INDI server', display: 'Automatic', options: OPTIONS, ...props},
        attachTo: document.body,
    })
}

const highlighted = (wrapper: ReturnType<typeof mountBox>) => {
    const id = wrapper.get('input').attributes('aria-activedescendant')
    return id === undefined ? null : wrapper.get(`[id="${id}"]`).text()
}

describe('BaseComboBox', () => {
    it('shows its value closed and the value to edit once focused', async () => {
        const wrapper = mountBox({display: 'Manual — pi.lan:7624', editValue: 'pi.lan:7624'})
        const input = wrapper.get('input')
        expect(input.element.value).toBe('Manual — pi.lan:7624')
        expect(wrapper.get('[role=listbox]').isVisible()).toBe(false)

        await input.trigger('focus')

        expect(input.element.value).toBe('pi.lan:7624')
        expect(wrapper.get('[role=listbox]').isVisible()).toBe(true)
        wrapper.unmount()
    })

    it('selects a clicked option', async () => {
        const wrapper = mountBox()
        await wrapper.get('input').trigger('focus')

        await wrapper.findAll('[role=option]')[2]!.trigger('mousedown')

        expect(wrapper.emitted('select')).toEqual([['off']])
        expect(wrapper.emitted('submit')).toBeUndefined()
        wrapper.unmount()
    })

    it('never selects a disabled option', async () => {
        const wrapper = mountBox()
        await wrapper.get('input').trigger('focus')
        await wrapper.findAll('[role=option]')[1]!.trigger('mousedown')
        expect(wrapper.emitted('select')).toBeUndefined()
        wrapper.unmount()
    })

    it('moves with the arrow keys past disabled options and selects with Enter', async () => {
        const wrapper = mountBox()
        const input = wrapper.get('input')
        await input.trigger('focus')

        await input.trigger('keydown', {key: 'ArrowDown'})
        await input.trigger('keydown', {key: 'ArrowDown'})
        expect(input.attributes('aria-activedescendant')).toBe(wrapper.findAll('[role=option]')[2]!.attributes('id'))
        await input.trigger('keydown', {key: 'Enter'})

        expect(wrapper.emitted('select')).toEqual([['off']])
        wrapper.unmount()
    })

    it('submits typed text on Enter, once', async () => {
        const wrapper = mountBox()
        const input = wrapper.get('input')
        await input.trigger('focus')
        await input.setValue('pi.lan:7625')
        expect(wrapper.emitted('submit')).toBeUndefined()

        await input.trigger('keydown', {key: 'Enter'})

        expect(wrapper.emitted('submit')).toEqual([['pi.lan:7625']])
        wrapper.unmount()
    })

    it('submits typed text on leaving the field, and nothing when nothing was typed', async () => {
        const wrapper = mountBox({editValue: 'pi.lan:7624'})
        const input = wrapper.get('input')
        await input.trigger('focus')
        await input.trigger('blur')
        expect(wrapper.emitted('submit')).toBeUndefined()

        await input.trigger('focus')
        await input.setValue('other.lan')
        await input.trigger('blur')
        expect(wrapper.emitted('submit')).toEqual([['other.lan']])
        expect(input.element.value).toBe('Automatic')
        wrapper.unmount()
    })

    it('closes the list on Escape, puts the value to edit back and keeps focus, sending nothing', async () => {
        const wrapper = mountBox({editValue: 'pi.lan:7624'})
        const input = wrapper.get('input')
        input.element.focus()
        await input.setValue('half typed')

        await input.trigger('keydown', {key: 'Escape'})

        expect(document.activeElement).toBe(input.element)
        expect(input.element.value).toBe('pi.lan:7624')
        expect(input.attributes('aria-expanded')).toBe('false')
        expect(wrapper.get('[role=listbox]').isVisible()).toBe(false)
        input.element.blur()
        await flushPromises()
        expect(input.element.value).toBe('Automatic')
        expect(wrapper.emitted('submit')).toBeUndefined()
        expect(wrapper.emitted('select')).toBeUndefined()
        wrapper.unmount()
    })

    it('reopens the list after Escape from the arrow keys or the toggle', async () => {
        const wrapper = mountBox()
        const input = wrapper.get('input')
        input.element.focus()
        await input.trigger('keydown', {key: 'Escape'})

        await input.trigger('keydown', {key: 'ArrowDown'})
        expect(wrapper.get('[role=listbox]').isVisible()).toBe(true)

        await input.trigger('keydown', {key: 'Escape'})
        await wrapper.get('button').trigger('mousedown')
        expect(wrapper.get('[role=listbox]').isVisible()).toBe(true)
        wrapper.unmount()
    })

    it('selects the whole value to edit on focus, so typing replaces it', async () => {
        const wrapper = mountBox({display: 'Manual — pi.lan:7624', editValue: 'pi.lan:7624'})
        const input = wrapper.get('input')

        input.element.focus()
        await flushPromises()

        expect(input.element.value).toBe('pi.lan:7624')
        expect([input.element.selectionStart, input.element.selectionEnd]).toEqual([0, 'pi.lan:7624'.length])
        wrapper.unmount()
    })

    it.each([
        ['ArrowDown', 'Automatic'],
        ['ArrowUp', 'pi.lan:7624'],
    ])('starts %s from the first or last option when none is highlighted', async (key, first) => {
        const wrapper = mountBox({options: [...OPTIONS, {id: 'pi', label: 'pi.lan:7624'}]})
        const input = wrapper.get('input')
        await input.trigger('focus')

        await input.trigger('keydown', {key})

        expect(highlighted(wrapper)).toBe(first)
        wrapper.unmount()
    })

    it('moves up past disabled options, wrapping round', async () => {
        const wrapper = mountBox()
        const input = wrapper.get('input')
        await input.trigger('focus')

        const seen = []
        for (let i = 0; i < 3; i++) {
            await input.trigger('keydown', {key: 'ArrowUp'})
            seen.push(highlighted(wrapper))
        }

        expect(seen).toEqual(['Off', 'Automatic', 'Off'])
        wrapper.unmount()
    })

    it('reaches the only enabled option with ArrowUp when it is the last', async () => {
        const wrapper = mountBox({options: [
            {id: 'a', label: 'A', disabled: true},
            {id: 'b', label: 'B', disabled: true},
            {id: 'c', label: 'C'},
        ]})
        const input = wrapper.get('input')
        await input.trigger('focus')

        await input.trigger('keydown', {key: 'ArrowUp'})
        expect(highlighted(wrapper)).toBe('C')
        await input.trigger('keydown', {key: 'ArrowUp'})
        expect(highlighted(wrapper)).toBe('C')
        await input.trigger('keydown', {key: 'Enter'})
        expect(wrapper.emitted('select')).toEqual([['c']])
        wrapper.unmount()
    })

    it('marks the current option selected, and the keyboard highlight only as active', async () => {
        const wrapper = mountBox({selected: 'off'})
        const input = wrapper.get('input')
        await input.trigger('focus')

        await input.trigger('keydown', {key: 'ArrowDown'})

        const rows = wrapper.findAll('[role=option]')
        expect(rows.map((row) => row.attributes('aria-selected'))).toEqual(['false', 'false', 'true'])
        expect(rows.map((row) => row.classes('active'))).toEqual([true, false, false])
        expect(highlighted(wrapper)).toBe('Automatic')
        wrapper.unmount()
    })

    it('follows the highlighted option when the list changes while open, or drops a gone or disabled one', async () => {
        const wrapper = mountBox()
        const input = wrapper.get('input')
        await input.trigger('focus')
        await input.trigger('keydown', {key: 'ArrowUp'})
        expect(highlighted(wrapper)).toBe('Off')

        await wrapper.setProps({options: [{id: 'pi', label: 'pi.lan:7624'}, ...OPTIONS]})
        expect(highlighted(wrapper)).toBe('Off')

        await wrapper.setProps({options: [{id: 'off', label: 'Off', disabled: true}, ...OPTIONS.slice(0, 2)]})
        expect(highlighted(wrapper)).toBeNull()

        await input.trigger('keydown', {key: 'ArrowDown'})
        await wrapper.setProps({options: [{id: 'pi', label: 'pi.lan:7624'}]})
        expect(highlighted(wrapper)).toBeNull()
        await input.trigger('keydown', {key: 'Enter'})
        expect(wrapper.emitted('select')).toBeUndefined()
        wrapper.unmount()
    })

    it('ignores Enter while an input method is composing', async () => {
        const wrapper = mountBox()
        const input = wrapper.get('input')
        await input.trigger('focus')
        await input.setValue('pi.lan')
        await input.trigger('keydown', {key: 'ArrowDown'})

        await input.trigger('keydown', {key: 'Enter', isComposing: true})
        expect(wrapper.emitted('select')).toBeUndefined()
        expect(wrapper.emitted('submit')).toBeUndefined()

        await input.trigger('keydown', {key: 'Enter'})
        expect(wrapper.emitted('select')).toEqual([['auto']])
        wrapper.unmount()
    })
})
