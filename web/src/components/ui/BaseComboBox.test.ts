import {mount} from '@vue/test-utils'
import BaseComboBox from './BaseComboBox.vue'
import type {ComboOption} from './BaseComboBox.vue'

const OPTIONS: ComboOption[] = [
    {id: 'auto', label: 'Automatic'},
    {id: 'busy', label: 'busy.lan:7624', detail: 'no driver running', disabled: true},
    {id: 'off', label: 'Off'},
]

function mountBox(props: Partial<{display: string; editValue: string}> = {}) {
    return mount(BaseComboBox, {
        props: {label: 'INDI server', display: 'Automatic', options: OPTIONS, ...props},
        attachTo: document.body,
    })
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

    it('puts the shown value back on Escape and sends nothing', async () => {
        const wrapper = mountBox()
        const input = wrapper.get('input')
        await input.trigger('focus')
        await input.setValue('half typed')

        await input.trigger('keydown', {key: 'Escape'})

        expect(input.element.value).toBe('Automatic')
        expect(wrapper.emitted('submit')).toBeUndefined()
        expect(wrapper.emitted('select')).toBeUndefined()
        wrapper.unmount()
    })
})
