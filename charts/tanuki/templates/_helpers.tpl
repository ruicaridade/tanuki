{{- define "tanuki.fullname" -}}
{{- if contains .Chart.Name .Release.Name -}}
{{- .Release.Name | trunc 63 | trimSuffix "-" -}}
{{- else -}}
{{- printf "%s-%s" .Release.Name .Chart.Name | trunc 63 | trimSuffix "-" -}}
{{- end -}}
{{- end -}}

{{- define "tanuki.serviceAccountName" -}}
{{- if .Values.serviceAccount.create -}}
{{- default (include "tanuki.fullname" .) .Values.serviceAccount.name -}}
{{- else -}}
{{- default "default" .Values.serviceAccount.name -}}
{{- end -}}
{{- end -}}

{{- define "tanuki.commonLabels" -}}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/part-of: tanuki
{{- end -}}

{{- define "tanuki.selectorLabels" -}}
app.kubernetes.io/name: tanuki
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{- define "tanuki.workerSelectorLabels" -}}
app.kubernetes.io/name: tanuki-worker
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{- define "tanuki.imageReference" -}}
{{- if .digest -}}
{{- if not (regexMatch "^sha256:[a-f0-9]{64}$" .digest) -}}
{{- fail "an image digest must look like sha256:<64 hexadecimal digits>" -}}
{{- end -}}
{{- printf "%s:%s@%s" .repository .tag .digest -}}
{{- else -}}
{{- printf "%s:%s" .repository .tag -}}
{{- end -}}
{{- end -}}

{{- define "tanuki.image" -}}
{{- $tag := default .Chart.AppVersion .Values.image.tag -}}
{{- include "tanuki.imageReference" (dict "repository" .Values.image.repository "tag" $tag "digest" .Values.image.digest) -}}
{{- end -}}

{{- define "tanuki.workerImage" -}}
{{- $tag := default (default .Chart.AppVersion .Values.image.tag) .Values.workerImage.tag -}}
{{- include "tanuki.imageReference" (dict "repository" .Values.workerImage.repository "tag" $tag "digest" .Values.workerImage.digest) -}}
{{- end -}}

{{- define "tanuki.secretName" -}}
{{- default (include "tanuki.fullname" .) .Values.existingSecret -}}
{{- end -}}

{{- define "tanuki.postgresql.fullname" -}}
{{- printf "%s-postgresql" (include "tanuki.fullname" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "tanuki.postgresql.secretName" -}}
{{- default (include "tanuki.postgresql.fullname" .) .Values.postgresql.existingSecret -}}
{{- end -}}

{{- define "tanuki.postgresql.selectorLabels" -}}
app.kubernetes.io/name: postgresql
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{- define "tanuki.signIn.secretName" -}}
{{- default (printf "%s-sign-in" (include "tanuki.fullname" .)) .Values.signIn.existingSecret -}}
{{- end -}}

{{- define "tanuki.signIn.issuer" -}}
{{- $public := urlParse .Values.publicUrl -}}
{{- if eq $public.scheme "https" -}}
{{- printf "https://%s/sign-in" $public.host -}}
{{- else if and (eq $public.scheme "http") (eq $public.hostname "localhost") -}}
{{- printf "http://localhost:%d/sign-in" (.Values.signIn.port | int) -}}
{{- else -}}
{{- fail "signIn.enabled needs a publicUrl that starts with https:// or http://localhost" -}}
{{- end -}}
{{- end -}}

{{- define "tanuki.signIn.emails" -}}
{{- $emails := default .Values.adminEmails .Values.signIn.emails -}}
{{- if not $emails -}}
{{- fail "signIn.enabled needs signIn.emails or adminEmails" -}}
{{- end -}}
{{- $lowered := list -}}
{{- range $emails }}{{ $lowered = append $lowered (lower .) }}{{ end -}}
{{- $lowered | uniq | toJson -}}
{{- end -}}

{{- define "tanuki.runtimes" -}}
{{- $runtimes := list -}}
{{- $named := false -}}
{{- range .Values.workers -}}
{{- if .secretName -}}
{{- $named = true -}}
{{- else -}}
{{- $runtime := required "a worker without a secretName needs a runtimeName or a provider" (default .provider .runtimeName) -}}
{{- $runtimes = append $runtimes (dict "worker" .name "runtime" $runtime) -}}
{{- end -}}
{{- end -}}
{{- if and $named $runtimes -}}
{{- fail "give every worker a secretName, or none of them" -}}
{{- end -}}
{{- $runtimes | toJson -}}
{{- end -}}

{{- define "tanuki.workers.secretName" -}}
{{- printf "%s-workers" (include "tanuki.fullname" .) -}}
{{- end -}}

{{- define "tanuki.environment" -}}
- name: TANUKI_HOST
  value: 0.0.0.0
- name: TANUKI_PORT
  value: {{ .Values.port | quote }}
- name: TANUKI_HEALTH_PORT
  value: {{ .Values.healthPort | quote }}
- name: TANUKI_VERSION
  value: {{ default .Chart.AppVersion .Values.image.tag | quote }}
- name: TANUKI_SECRET_KEY
  valueFrom:
    secretKeyRef:
      name: {{ include "tanuki.secretName" . }}
      key: secret-key
{{- with .Values.publicUrl }}
- name: TANUKI_PUBLIC_URL
  value: {{ . | quote }}
{{- end }}
{{- with .Values.clientAddressHeader }}
- name: TANUKI_CLIENT_ADDRESS_HEADER
  value: {{ . | quote }}
{{- end }}
{{- if .Values.apiDocs }}
- name: TANUKI_API_DOCS
  value: "true"
{{- end }}
{{- with .Values.adminEmails }}
- name: TANUKI_ADMIN_EMAILS
  value: {{ join "," . | quote }}
{{- end }}
{{- with .Values.plugins }}
- name: TANUKI_PLUGINS
  value: {{ join "," . | quote }}
{{- end }}
{{- if .Values.signIn.enabled }}
- name: TANUKI_SIGN_IN_ISSUER
  value: {{ include "tanuki.signIn.issuer" . | quote }}
{{- end }}
{{- if include "tanuki.runtimes" . | fromJsonArray }}
- name: TANUKI_RUNTIMES
  valueFrom:
    secretKeyRef:
      name: {{ include "tanuki.workers.secretName" . }}
      key: runtimes.json
{{- end }}
{{- if .Values.postgresql.enabled }}
- name: TANUKI_DATABASE_URL
  valueFrom:
    secretKeyRef:
      name: {{ include "tanuki.postgresql.secretName" . }}
      key: database-url
{{- end }}
{{- if .Values.computers.enabled }}
{{- $computers := .Values.computers }}
- name: TANUKI_POD_ADDRESS
  valueFrom:
    fieldRef:
      fieldPath: status.podIP
- name: TANUKI_COMPUTERS_NAMESPACE
  value: {{ include "tanuki.computers.namespace" . | quote }}
- name: TANUKI_COMPUTERS_IMAGE
  value: {{ include "tanuki.imageReference" (dict "repository" $computers.image.repository "tag" (default (default .Chart.AppVersion .Values.image.tag) $computers.image.tag) "digest" $computers.image.digest) | quote }}
- name: TANUKI_COMPUTERS_BROWSER
  value: {{ $computers.browser.enabled | quote }}
- name: TANUKI_COMPUTERS_BROWSER_IDLE_SECONDS
  value: {{ $computers.browser.idleSeconds | int | quote }}
- name: TANUKI_COMPUTERS_ISOLATION
  value: {{ join "," $computers.isolation | quote }}
- name: TANUKI_COMPUTERS_AWAKE_LIMIT
  value: {{ $computers.awakeLimit | int | quote }}
- name: TANUKI_COMPUTERS_IDLE_SECONDS
  value: {{ $computers.idleSeconds | int | quote }}
- name: TANUKI_COMPUTERS_BACKGROUND_SECONDS
  value: {{ $computers.backgroundSeconds | int | quote }}
- name: TANUKI_COMPUTERS_START_SECONDS
  value: {{ $computers.startSeconds | int | quote }}
- name: TANUKI_COMPUTERS_CPU
  value: {{ $computers.resources.limits.cpu | quote }}
- name: TANUKI_COMPUTERS_CPU_REQUEST
  value: {{ $computers.resources.requests.cpu | quote }}
- name: TANUKI_COMPUTERS_MEMORY
  value: {{ $computers.resources.limits.memory | quote }}
- name: TANUKI_COMPUTERS_MEMORY_REQUEST
  value: {{ $computers.resources.requests.memory | quote }}
- name: TANUKI_COMPUTERS_DISK_GIGABYTES
  value: {{ $computers.disk.gigabytes | int | quote }}
{{- with $computers.disk.storageClassName }}
- name: TANUKI_COMPUTERS_STORAGE_CLASS
  value: {{ . | quote }}
{{- end }}
{{- with $computers.imagePullSecrets }}
- name: TANUKI_COMPUTERS_IMAGE_PULL_SECRETS
  value: {{ join "," . | quote }}
{{- end }}
- name: TANUKI_COMPUTERS_NODE_SELECTOR
  value: {{ $computers.nodeSelector | toJson | quote }}
- name: TANUKI_COMPUTERS_TOLERATIONS
  value: {{ $computers.tolerations | toJson | quote }}
- name: TANUKI_COMPUTERS_BLOCKED_ADDRESSES
  value: {{ concat (list (printf "$(TANUKI_POD_ADDRESS):%d" (.Values.port | int))) (include "tanuki.nodePorts" . | fromJsonArray) $computers.blockedAddresses | join "," | quote }}
{{- if $computers.allowOpenNetwork }}
- name: TANUKI_COMPUTERS_ALLOW_OPEN_NETWORK
  value: "true"
{{- end }}
{{- end }}
{{- with .Values.env }}
{{ toYaml . }}
{{- end }}
{{- end -}}

{{- define "tanuki.nodePorts" -}}
{{- $ports := list -}}
{{- range $address := .Values.nodeAddresses -}}
{{- if not (contains "/" $address) -}}
{{- range list 22 443 6443 10250 -}}
{{- $ports = append $ports (printf (ternary "[%s]:%d" "%s:%d" (contains ":" $address)) $address (int .)) -}}
{{- end -}}
{{- end -}}
{{- end -}}
{{- $ports | toJson -}}
{{- end -}}

{{- define "tanuki.nodeRanges" -}}
{{- $ranges := list -}}
{{- range .Values.nodeAddresses -}}
{{- if contains "/" . -}}
{{- $ranges = append $ranges . -}}
{{- else -}}
{{- $ranges = append $ranges (printf "%s/%s" . (ternary "128" "32" (contains ":" .))) -}}
{{- end -}}
{{- end -}}
{{- $ranges | toJson -}}
{{- end -}}

{{- define "tanuki.computers.namespace" -}}
{{- default (printf "%s-computers" .Release.Namespace) .Values.computers.namespace -}}
{{- end -}}

{{- define "tanuki.separateWorkers" -}}
{{- range .Values.workers }}{{ if .url }}true{{ end }}{{ end -}}
{{- end -}}

{{- define "tanuki.dnsPeers" -}}
- namespaceSelector:
    matchLabels:
      kubernetes.io/metadata.name: kube-system
  podSelector:
    matchLabels:
      k8s-app: kube-dns
{{- range .addresses }}
- ipBlock:
    cidr: {{ . | quote }}
{{- end }}
{{- end -}}

{{- define "tanuki.publicPeers" -}}
- ipBlock:
    cidr: 0.0.0.0/0
    except:
      - 10.0.0.0/8
      - 100.64.0.0/10
      - 168.63.129.16/32
      - 169.254.0.0/16
      - 172.16.0.0/12
      - 192.0.0.0/24
      - 192.168.0.0/16
      - 198.18.0.0/15
      - 224.0.0.0/3
      {{- range .except }}
      {{- if not (contains ":" .) }}
      - {{ . | quote }}
      {{- end }}
      {{- end }}
- ipBlock:
    cidr: ::/0
    except:
      - 64:ff9b::/96
      - 64:ff9b:1::/48
      - 2002::/16
      - fc00::/7
      - fe80::/10
      - ff00::/8
      {{- range .except }}
      {{- if contains ":" . }}
      - {{ . | quote }}
      {{- end }}
      {{- end }}
{{- end -}}

{{- define "tanuki.workerContainer" -}}
{{- $worker := .worker -}}
image: {{ $worker.image | default (include "tanuki.workerImage" .root) | quote }}
imagePullPolicy: {{ .root.Values.image.pullPolicy }}
command: {{ $worker.command | default (list "tanuki-worker") | toJson }}
securityContext:
  {{- toYaml .root.Values.securityContext | nindent 2 }}
env:
  - name: TANUKI_WORKER_URL
    value: {{ $worker.url | default (printf "http://127.0.0.1:%d" (.root.Values.port | int)) | quote }}
  {{- with $worker.provider }}
  - name: TANUKI_WORKER_PROVIDER
    value: {{ . | quote }}
  {{- end }}
  {{- if hasKey $worker "runtimeName" }}
  {{- if not (regexMatch "^[a-z][a-z0-9_-]{0,62}$" $worker.runtimeName) }}
  {{- fail "invalid worker runtimeName" }}
  {{- end }}
  - name: TANUKI_WORKER_NAME
    value: {{ $worker.runtimeName | quote }}
  {{- end }}
  {{- with $worker.models }}
  - name: TANUKI_WORKER_MODELS
    value: {{ . | toJson | quote }}
  {{- end }}
  {{- with $worker.turns }}
  - name: TANUKI_WORKER_TURNS
    value: {{ . | int | quote }}
  {{- end }}
  - name: TANUKI_WORKER_TOKEN
    valueFrom:
      secretKeyRef:
        name: {{ $worker.secretName | default (include "tanuki.workers.secretName" .root) }}
        key: {{ ternary "token" $worker.name (not (empty $worker.secretName)) }}
  {{- with $worker.env }}
  {{- toYaml . | nindent 2 }}
  {{- end }}
resources: {{ $worker.resources | default .root.Values.workerResources | toYaml | nindent 2 }}
volumeMounts:
  - name: tmp
    mountPath: /tmp
  {{- with $worker.storage }}
  - name: worker-{{ $worker.name }}
    mountPath: {{ .mountPath | default "/data" }}
  {{- end }}
{{- end -}}

{{- define "tanuki.workerVolume" -}}
{{- with .worker.storage -}}
- name: worker-{{ $.worker.name }}
  persistentVolumeClaim:
    claimName: {{ .existingClaim | default (printf "%s-worker-%s" (include "tanuki.fullname" $.root) $.worker.name) }}
{{- end }}
{{- end -}}
