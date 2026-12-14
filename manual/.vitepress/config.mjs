import { defineConfig } from 'vitepress'

// https://vitepress.dev/reference/site-config
export default defineConfig({
  title: "Night Amplifier",
  description: "User Manual for Night Amplifier",
  base: '/night-amplifier/', // For github pages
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
