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
app.kubernetes.io/instance: {{ .root.Release.Name }}
app.kubernetes.io/component: {{ .component }}
{{- if .bot }}
tanuki.dev/bot: {{ .bot }}
{{- end }}
{{- end -}}

{{- define "tanuki.workload" -}}
{{- $root := .root -}}
{{- $values := $root.Values -}}
{{- $config := .config -}}
{{- $image := printf "%s:%s" .image.repository (default $root.Chart.AppVersion .image.tag) -}}
{{- $volumeName := "data" -}}
apiVersion: v1
kind: PersistentVolumeClaim
metadata:
  name: {{ .name }}
  annotations:
    helm.sh/resource-policy: keep
  labels:
    {{- include "tanuki.commonLabels" $root | nindent 4 }}
    {{- include "tanuki.selectorLabels" . | nindent 4 }}
spec:
  accessModes: [ReadWriteOnce]
  {{- with $config.persistence.storageClassName }}
  storageClassName: {{ . }}
  {{- end }}
  resources:
    requests:
      storage: {{ $config.persistence.size }}
---
apiVersion: v1
kind: Service
metadata:
  name: {{ .name }}
  labels:
    {{- include "tanuki.commonLabels" $root | nindent 4 }}
    {{- include "tanuki.selectorLabels" . | nindent 4 }}
spec:
  type: ClusterIP
  selector:
    {{- include "tanuki.selectorLabels" . | nindent 4 }}
  ports:
    - name: http
      port: {{ .port }}
      targetPort: http
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: {{ .name }}
  labels:
    {{- include "tanuki.commonLabels" $root | nindent 4 }}
    {{- include "tanuki.selectorLabels" . | nindent 4 }}
spec:
  replicas: 1
  strategy:
    type: Recreate
  selector:
    matchLabels:
      {{- include "tanuki.selectorLabels" . | nindent 6 }}
  template:
    metadata:
      labels:
        {{- include "tanuki.commonLabels" $root | nindent 8 }}
        {{- include "tanuki.selectorLabels" . | nindent 8 }}
    spec:
      serviceAccountName: {{ include "tanuki.serviceAccountName" $root }}
      automountServiceAccountToken: false
      terminationGracePeriodSeconds: {{ $values.lifecycle.terminationGracePeriodSeconds }}
      {{- with $values.imagePullSecrets }}
      imagePullSecrets:
        {{- toYaml . | nindent 8 }}
      {{- end }}
      securityContext:
        {{- toYaml $values.podSecurityContext | nindent 8 }}
      {{- if $values.migrations.enabled }}
      initContainers:
        - name: migrate
          image: {{ $image }}
          imagePullPolicy: {{ $values.image.pullPolicy }}
          command: [alembic, --name, {{ .component }}, upgrade, head]
          env:
            {{- include "tanuki.environment" . | nindent 12 }}
          {{- with $config.envFrom }}
          envFrom:
            {{- toYaml . | nindent 12 }}
          {{- end }}
          securityContext:
            {{- toYaml $values.securityContext | nindent 12 }}
          resources:
            {{- toYaml $config.resources | nindent 12 }}
          volumeMounts:
            - name: {{ $volumeName }}
              mountPath: /data
      {{- end }}
      containers:
        - name: {{ .component }}
          image: {{ $image }}
          imagePullPolicy: {{ $values.image.pullPolicy }}
          ports:
            - name: http
              containerPort: {{ .port }}
          env:
            {{- include "tanuki.environment" . | nindent 12 }}
          {{- with $config.envFrom }}
          envFrom:
            {{- toYaml . | nindent 12 }}
          {{- end }}
          startupProbe:
            httpGet:
              path: /startupz
              port: http
            {{- toYaml $values.probes.startup | nindent 12 }}
          livenessProbe:
            httpGet:
              path: /livez
              port: http
            {{- toYaml $values.probes.liveness | nindent 12 }}
          readinessProbe:
            httpGet:
              path: /readyz
              port: http
            {{- toYaml $values.probes.readiness | nindent 12 }}
          lifecycle:
            preStop:
              sleep:
                seconds: {{ $values.lifecycle.preStopSleepSeconds }}
          securityContext:
            {{- toYaml $values.securityContext | nindent 12 }}
          resources:
            {{- toYaml $config.resources | nindent 12 }}
          volumeMounts:
            - name: {{ $volumeName }}
              mountPath: /data
            - name: tmp
              mountPath: /tmp
      volumes:
        - name: {{ $volumeName }}
          persistentVolumeClaim:
            claimName: {{ .name }}
        - name: tmp
          emptyDir: {}
      {{- with $values.nodeSelector }}
      nodeSelector:
        {{- toYaml . | nindent 8 }}
      {{- end }}
      {{- with $values.tolerations }}
      tolerations:
        {{- toYaml . | nindent 8 }}
      {{- end }}
      {{- with $values.affinity }}
      affinity:
        {{- toYaml . | nindent 8 }}
      {{- end }}
{{- end -}}

{{- define "tanuki.environment" -}}
{{- $prefix := printf "TANUKI_%s_" (upper .component) -}}
- name: {{ $prefix }}DATABASE_URL
  value: sqlite+aiosqlite:////data/{{ .component }}.db
- name: {{ $prefix }}HOST
  value: 0.0.0.0
- name: {{ $prefix }}PORT
  value: {{ .port | quote }}
{{- range $name, $value := .settings }}
- name: {{ $prefix }}{{ upper $name }}
  value: {{ $value | quote }}
{{- end }}
{{- with .config.env }}
{{ toYaml . }}
{{- end }}
{{- end -}}
