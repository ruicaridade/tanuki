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

{{- define "tanuki.image" -}}
{{- printf "%s:%s" .Values.image.repository (default .Chart.AppVersion .Values.image.tag) -}}
{{- end -}}

{{- define "tanuki.postgresql.fullname" -}}
{{- printf "%s-postgresql" (include "tanuki.fullname" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "tanuki.postgresql.selectorLabels" -}}
app.kubernetes.io/name: postgresql
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end -}}

{{- define "tanuki.environment" -}}
- name: TANUKI_HOST
  value: 0.0.0.0
- name: TANUKI_PORT
  value: {{ .Values.port | quote }}
- name: TANUKI_VERSION
  value: {{ default .Chart.AppVersion .Values.image.tag | quote }}
- name: TANUKI_DISPATCH_CONCURRENCY
  value: {{ .Values.dispatch.concurrency | quote }}
- name: TANUKI_DEFAULT_BOT_CONCURRENCY
  value: {{ .Values.dispatch.botConcurrency | quote }}
{{- with .Values.archiveBucket }}
- name: TANUKI_ARCHIVE_BUCKET
  value: {{ . | quote }}
{{- end }}
- name: TANUKI_SECRET_KEY
  valueFrom:
    secretKeyRef:
      name: {{ include "tanuki.fullname" . }}
      key: secret-key
{{- with .Values.publicUrl }}
- name: TANUKI_PUBLIC_URL
  value: {{ . | quote }}
{{- end }}
{{- with .Values.adminEmails }}
- name: TANUKI_ADMIN_EMAILS
  value: {{ join "," . | quote }}
{{- end }}
{{- with .Values.oidc.issuer }}
- name: TANUKI_OIDC_ISSUER
  value: {{ . | quote }}
{{- end }}
{{- with .Values.oidc.audience }}
- name: TANUKI_OIDC_AUDIENCE
  value: {{ . | quote }}
{{- end }}
{{- if .Values.postgresql.enabled }}
- name: TANUKI_DATABASE_URL
  valueFrom:
    secretKeyRef:
      name: {{ include "tanuki.postgresql.fullname" . }}
      key: database-url
{{- end }}
{{- with .Values.env }}
{{ toYaml . }}
{{- end }}
{{- end -}}
