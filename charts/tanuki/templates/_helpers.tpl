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

{{- define "tanuki.environment" -}}
- name: TANUKI_DATABASE_URL
  value: sqlite+aiosqlite:////data/tanuki.db
- name: TANUKI_HOST
  value: 0.0.0.0
- name: TANUKI_PORT
  value: {{ .Values.port | quote }}
{{- with .Values.env }}
{{ toYaml . }}
{{- end }}
{{- end -}}
