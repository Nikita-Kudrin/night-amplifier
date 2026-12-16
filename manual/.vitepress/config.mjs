import { defineConfig } from 'vitepress'
import license from 'rollup-plugin-license'
import { ALLOWED_LICENSES, licenseNotice } from '../../web/build/licenseNotice'

// The npm packages the manual ships (it is embedded in the binary), for `licenses.txt`; the
// notice template is the web UI's. Client build only: the SSR bundle renders pages at build
// time and ships nothing. The Inter font is not a module, so `about.hbs` credits it.
const thirdPartyNotice = {
  ...license({
    thirdParty: {
      multipleVersions: true,
      allow: { test: ALLOWED_LICENSES, failOnUnlicensed: true, failOnViolation: true },
      output: {
        file: new URL('../third-party-licenses.txt', import.meta.url).pathname,
        template: licenseNotice(
          'USER MANUAL (npm packages bundled into the application)',
          'The user manual the application serves is built with VitePress from these packages.',
        ),
      },
    },
  }),
  apply: (_config, env) => env.command === 'build' && !env.isSsrBuild,
}

// https://vitepress.dev/reference/site-config
export default defineConfig({
  title: "Night Amplifier",
  description: "User Manual for Night Amplifier",
  base: '/night-amplifier/', // For github pages
  vite: { plugins: [thirdPartyNotice] },
  themeConfig: {
    // https://vitepress.dev/reference/default-theme-config
    nav: [
      { text: 'Home', link: '/' },
      { text: 'Getting Started', link: '/getting-started' },
      { text: 'Push-To', link: '/push-to' },
      { text: 'Pro', link: '/pro' }
    ],

    sidebar: [
      {
        text: 'Setup',
        items: [
          { text: 'Installation', link: '/installation' },
          { text: 'Getting Started', link: '/getting-started' },
          { text: 'Camera & Capture', link: '/camera-and-capture' }
        ]
      },
      {
        text: 'Observing',
        items: [
          { text: 'Live Stacking', link: '/stacking' },
          { text: 'Push-To (Pro)', link: '/push-to' },
          { text: 'Eyepiece Display', link: '/eyepiece-display' }
        ]
      },
      {
        text: 'Image Settings',
        items: [
          { text: 'Processing', link: '/processing' },
          { text: 'Sensor Corrections', link: '/sensor-corrections' },
          { text: 'Noise Reduction', link: '/noise-reduction' }
        ]
      },
      {
        text: 'Reference',
        items: [
          { text: 'Night Amplifier Pro', link: '/pro' },
          { text: 'Troubleshooting', link: '/troubleshooting' },
          { text: 'System Dependencies', link: '/system-dependencies' }
        ]
      }
    ],

    socialLinks: [
      { icon: 'github', link: 'https://github.com/Nikita-Kudrin/night-amplifier' }
    ]
  }
})
