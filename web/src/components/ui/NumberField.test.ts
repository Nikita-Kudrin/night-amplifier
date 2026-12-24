import {describe, expect, it, vi} from 'vitest'
import {flushPromises, mount} from '@vue/test-utils'
import NumberField from './NumberField.vue'

function field(commit: (value: number) => unknown, props: {modelValue?: number; valid?: (n: number) => boolean} = {}) {
    const wrapper = mount(NumberField, {props: {modelValue: 10, commit, ...props}})
    return {wrapper, input: wrapper.get<HTMLInputElement>('input')}
}

describe('NumberField', () => {
    it('commits a typed number', async () => {
        const commit = vi.fn()
        await field(commit).input.setValue('20')
        expect(commit).toHaveBeenCalledExactlyOnceWith(20)
    })

    it.each(['', '1.5'])('reads its value again for %j, committing nothing', async (typed) => {
        const commit = vi.fn()
        const {input} = field(commit, {valid: Number.isInteger})
        await input.setValue(typed)
        await flushPromises()
        expect(commit).not.toHaveBeenCalled()
        expect(input.element.value).toBe('10')
    })

    it('shows the value in force once a commit settles without changing it', async () => {
        let settle = () => {}
        const {input} = field(() => new Promise<void>((resolve) => (settle = resolve)))

        await input.setValue('70')
        await flushPromises()
        expect(input.element.value).toBe('70')

        settle()
        await flushPromises()
        expect(input.element.value).toBe('10')
    })

    it('leaves a number typed while the last one is saved', async () => {
        const {wrapper, input} = field(() => Promise.resolve())
        const saved = input.setValue('70')
        input.element.value = '71'
        await saved
        await flushPromises()
        expect(input.element.value).toBe('71')
        expect(wrapper.props('modelValue')).toBe(10)
    })
})
