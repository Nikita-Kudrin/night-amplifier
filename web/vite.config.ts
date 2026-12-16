import {defineConfig} from 'vitest/config'
import vue from '@vitejs/plugin-vue'
import license from 'rollup-plugin-license'
import {ALLOWED_LICENSES, licenseNotice} from './build/licenseNotice'

// The npm packages this bundle ships, for `licenses.txt` (`scripts/licenses.sh` reads the file,
// which is committed). Build only: tests and the dev server bundle nothing that ships.
const thirdPartyNotice = {
    ...license({
        thirdParty: {
            multipleVersions: true,
            allow: {test: ALLOWED_LICENSES, failOnUnlicensed: true, failOnViolation: true},
            output: {
                file: `${import.meta.dirname}/third-party-licenses.txt`,
                template: licenseNotice(
                    'WEB INTERFACE (npm packages bundled into the application)',
                    'The browser interface the application serves is built from these packages.',
                ),
            },
        },
    }),
    apply: 'build' as const,
}

export default defineConfig({
    plugins: [vue(), thirdPartyNotice],
    server: {
        port: 8844,
        proxy: {
            '/api': {
                target: 'http://localhost:9955',
                changeOrigin: true
            },
            '/ws': {
                target: 'ws://localhost:9955',
                ws: true
            }
        }
    },
    build: {
        outDir: 'dist',
        assetsDir: 'assets'
    },
    test: {
        environment: 'happy-dom',
        globals: true,
        include: ['src/**/*.{test,spec}.ts', 'build/**/*.test.ts'],
        setupFiles: ['src/testSetup.ts'],
        // Puts back what `vi.stubGlobal` replaced (`fetch`'s unmocked-call guard among them).
        unstubGlobals: true,
        coverage: {
            provider: 'v8',
            reporter: ['text', 'html'],
            // Every source file counts, imported by a test or not; test code never does.
            include: ['src/**/*.{ts,vue}'],
            exclude: [
                'src/**/*.test.ts',
                'src/**/*.d.ts',
                'src/**/__tests__/**',
                'src/test/**',
                'src/testSetup.ts',
                'src/main.ts',
                'src/composables/api.types.ts',
                'src/composables/api.events.ts',
            ],
            thresholds: {
                lines: 80,
                branches: 80,
                functions: 80,
                statements: 80
            }
        }
    }
})
