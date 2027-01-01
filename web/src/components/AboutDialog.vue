<script setup lang="ts">
import {computed, ref, onMounted} from 'vue'
import {getLicenseStatus, updateLicense} from '../composables/api'
import {useError} from '../composables/useError'
import {useCredits} from '../composables/useSoftwareLicenses'
import {BaseAlert, BaseDisclosure, BaseModal, BaseSpinner, ButtonGroup} from './ui'
import CreditsList from './CreditsList.vue'
import LicenseText from './LicenseText.vue'
import OtherComponents from './OtherComponents.vue'
import {DOWNLOAD_URL, PRO_UPGRADE_URL} from '../constants'
import type {Option} from '../constants/tables'
import type {LicenseStatus} from '../composables/api.types'

/** `licensed`: a pasted licence was accepted, and the server's Pro features are on. */
const emit = defineEmits<{close: []; licensed: []}>()

type Tab = 'license' | 'legal'

const TABS: readonly Option<Tab>[] = [
  {value: 'license', label: 'Pro License'},
  {value: 'legal', label: 'Credits & Legal'},
]
const activeTab = ref<Tab>('license')

const licenseStatus = ref<LicenseStatus | null>(null)
/** A build from public source has nothing to unlock. Unknown, it shows the form and the error. */
const canActivate = computed(() => licenseStatus.value?.can_activate ?? true)
const licenseToken = ref('')
const isLoadingLicense = ref(true)
const licenseSuccess = ref(false)
const {error: licenseError, loading: isUpdatingLicense, withErrorHandling} = useError()

const {
  version,
  coreTitle,
  coreLicense,
  credits,
  others,
  notes,
  texts,
  loading: isLoadingSoftware,
  error: softwareError,
  load: loadSoftware,
} = useCredits()

async function fetchLicenseStatus() {
  await withErrorHandling(async () => {
    licenseStatus.value = await getLicenseStatus()
  })
  isLoadingLicense.value = false
}

async function handleUpdateLicense() {
  const token = licenseToken.value.trim()
  if (!token) return
  licenseSuccess.value = false
  await withErrorHandling(async () => {
    licenseStatus.value = await updateLicense(token)
    licenseSuccess.value = true
    licenseToken.value = ''
    emit('licensed')
  })
}

function formatDate(dateString: string) {
  if (!dateString) return ''
  const date = new Date(dateString)
  return new Intl.DateTimeFormat('en-US', {
    year: 'numeric',
    month: 'long',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit'
  }).format(date)
}

function getDaysLeft(expiresAt: string) {
  if (!expiresAt) return 0
  const diff = new Date(expiresAt).getTime() - new Date().getTime()
  return Math.ceil(diff / (1000 * 60 * 60 * 24))
}

onMounted(fetchLicenseStatus)
</script>

<template>
  <BaseModal
    class="about-modal"
    title="About NightAmplifier" 
    max-width="600px" 
    no-padding
    @close="$emit('close')"
  >
    <template #title-extra>
      <span v-if="version" class="version-badge">v{{ version }}</span>
    </template>

    <template #default>
      <!-- Tabs -->
      <ButtonGroup v-model="activeTab" class="tabs" :options="TABS"/>

      <!-- Content: License -->
      <div v-if="activeTab === 'license'" class="tab-content">
        <div v-if="isLoadingLicense" class="loading-state">
          <BaseSpinner size="md" />
          <p>Checking license status...</p>
        </div>
        
        <div v-else class="license-info">
          <!-- Active License Display -->
          <div v-if="licenseStatus?.active && licenseStatus?.details" class="active-license-card">
            <div class="status-badge tone-success">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" />
              </svg>
              Pro License Active
            </div>
            
            <div class="license-details">
              <div class="detail-row">
                <span class="detail-label">Licensed to:</span>
                <span class="detail-value">{{ licenseStatus.details.name }}</span>
              </div>
              <div class="detail-row">
                <span class="detail-label">Email:</span>
                <span class="detail-value">{{ licenseStatus.details.email }}</span>
              </div>
              <div class="detail-row">
                <span class="detail-label">Expires:</span>
                <span class="detail-value">
                  {{ formatDate(licenseStatus.details.expires_at) }}
                  <span class="days-left">({{ getDaysLeft(licenseStatus.details.expires_at) }} days left)</span>
                </span>
              </div>
            </div>
          </div>
          
          <!-- No License Display -->
          <div v-else class="no-license-card">
            <div class="status-badge tone-warning">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <circle cx="12" cy="12" r="10"></circle>
                <line x1="12" y1="8" x2="12" y2="12"></line>
                <line x1="12" y1="16" x2="12.01" y2="16"></line>
              </svg>
              Pro License Not Active
            </div>
            <p v-if="canActivate" class="community-text">
              You are using the free edition. A Pro license adds outlier rejection, background
              removal, noise reduction, comet stacking, GoTo and more. Paste yours below to unlock them, or
              <a :href="PRO_UPGRADE_URL" target="_blank" rel="noopener">get Night Amplifier Pro</a>.
            </p>
            <p v-else class="community-text">
              This build was made from the public source code and takes no license. To use one, install the free
              <a :href="DOWNLOAD_URL" target="_blank" rel="noopener">Night Amplifier download</a> and paste it there.
            </p>
          </div>

          <!-- Update License Form -->
          <div v-if="canActivate" class="update-license-section">
            <h3 class="section-subtitle">Update License Key</h3>
            
            <BaseAlert v-if="licenseError" bordered :dismissible="false">
              {{ licenseError }}
            </BaseAlert>

            <BaseAlert v-if="licenseSuccess" type="success" bordered :dismissible="false">
              License updated successfully! Enjoy NightAmplifier Pro.
            </BaseAlert>

            <textarea 
              v-model="licenseToken"
              class="input license-input"
              placeholder="Paste your license here..."
              rows="4"
            ></textarea>
            
            <button 
              class="btn btn-primary update-btn" 
              :disabled="!licenseToken.trim() || isUpdatingLicense"
              @click="handleUpdateLicense"
            >
              <BaseSpinner v-if="isUpdatingLicense" size="sm" light />
              <span v-else>Update License</span>
            </button>
          </div>
        </div>
      </div>

      <!-- Content: Credits & Legal, one answer: loaded, failed and retried together.
           Keyed so a switch starts at the top, not at the scroll the other tab left. -->
      <div v-else :key="activeTab" class="tab-content">
        <div v-if="isLoadingSoftware" class="loading-state">
          <BaseSpinner size="md" />
          <p>Loading license information...</p>
        </div>

        <template v-else-if="softwareError">
          <BaseAlert bordered :dismissible="false">
            Could not load the license information: {{ softwareError }}
          </BaseAlert>
          <button class="btn btn-primary retry-btn" @click="loadSoftware">Retry</button>
        </template>

        <!-- The edition's own licence, then every component with its own licence texts:
             the cards first, the rest by the notice's sections. All folded. -->
        <div v-else class="legal-sections">
          <BaseDisclosure class="core-license" :title="coreTitle || 'Night Amplifier License'">
            <LicenseText id="about-core-license" :text="coreLicense"/>
          </BaseDisclosure>

          <CreditsList :groups="credits" :texts="texts"/>

          <OtherComponents :groups="others" :notes="notes" :texts="texts"/>
        </div>
      </div>
    </template>
  </BaseModal>
</template>

<style scoped>
.version-badge {
  font-size: var(--fs-base);
  font-weight: normal;
  color: var(--text-muted);
  background: var(--surface-hover);
  padding: 0.25rem 0.5rem;
  border-radius: var(--radius-md);
  margin-left: 0.75rem;
}

/* The tabs stay put and only the tab's content scrolls: the long Credits list
   scrolled them out of reach, and a switch kept the other tab's scroll. */
.about-modal :deep(.base-modal-body) {
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}

/* The tabs: a segmented control at tab size. Both rows keep a scrollbar's gutter, so the
   tabs line up with the content whether or not it scrolls. */
.tabs {
  padding: 0.75rem 1.5rem 0.25rem;
  flex-shrink: 0;
  overflow: hidden;
  scrollbar-gutter: stable;
}

.tabs :deep(.btn-option) {
  padding: 0.5rem;
  font-size: var(--fs-lg);
  font-weight: 600;
  /* A narrow phone may still outgrow the row: wrap a label rather than clip it. */
  min-width: 0;
  white-space: normal;
}

@media (max-width: 768px) {
  .tabs :deep(.btn-option) {
    font-size: var(--fs-base);
  }
}

/* Content Area */
.tab-content {
  padding: 1.5rem;
  overflow-y: auto;
  flex: 1;
  min-height: 0;
  scrollbar-gutter: stable;
}

.legal-sections {
  display: flex;
  flex-direction: column;
  gap: 1.25rem;
}

.retry-btn {
  margin-top: 1rem;
}

/* License Info Styles */
.active-license-card, .no-license-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  padding: 1.25rem;
  margin-bottom: 1.5rem;
}

.status-badge {
  display: inline-flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.5rem 0.75rem;
  border-radius: var(--radius-md);
  font-weight: 600;
  font-size: var(--fs-lg);
  margin-bottom: 1rem;
  color: var(--tone-fg);
  background: var(--tone-bg);
  border: 1px solid var(--tone-border);
}

.status-badge svg {
  width: 18px;
  height: 18px;
}

.license-details {
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.detail-row {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
  align-items: baseline;
}

.detail-label {
  color: var(--text-secondary);
  font-size: var(--fs-base);
  width: 90px;
}

.detail-value {
  color: var(--text-primary);
  font-weight: 500;
}

.days-left {
  color: var(--text-muted);
  font-weight: normal;
  font-size: 0.9em;
  margin-left: 0.5rem;
}

.community-text {
  color: var(--text-secondary);
  line-height: 1.5;
  margin: 0;
  font-size: var(--fs-lg);
}

/* Update License Section */
.update-license-section {
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.section-subtitle {
  margin: 0;
  font-size: var(--fs-xl);
  color: var(--text-primary);
  font-weight: 600;
}

.license-input {
  padding: 0.75rem;
  font-family: var(--font-mono);
  font-size: var(--fs-base);
  resize: vertical;
  min-height: 100px;
  background: var(--surface);
}

.update-btn {
  align-self: flex-end;
  padding: 0.5rem 1.5rem;
}
</style>
