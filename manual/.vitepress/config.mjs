import { defineConfig } from 'vitepress'
import { slug } from 'github-slugger'
import license from 'rollup-plugin-license'
import { ALLOWED_LICENSES, licenseNotice } from '../../web/build/licenseNotice'
import navigation from '../navigation.json'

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
  // GitHub's heading ids, so one `#anchor` works here, on GitHub and on skycontrast.com.
  markdown: { anchor: { slugify: slug } },
  vite: { plugins: [thirdPartyNotice] },
  themeConfig: {
    // https://vitepress.dev/reference/default-theme-config
    nav: [
      { text: 'Home', link: '/' },
      { text: 'Your First Stack', link: '/getting-started' },
      { text: 'GoTo / Push-To', link: '/push-to' },
      { text: 'Pro', link: '/pro' }
    ],

    search: { provider: 'local' },

    sidebar: navigation.sections.map(({ title, pages }) => ({
      text: title,
      items: pages.map((page) => ({ text: page.title, link: `/${page.id}` })),
    })),

    socialLinks: [
      { icon: 'github', link: 'https://github.com/Nikita-Kudrin/night-amplifier' }
    ]
  }
})
