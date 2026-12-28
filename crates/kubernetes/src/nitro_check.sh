metadata=169.254.169.254

answers() {
  timeout 2 bash -c "</dev/tcp/$1/$2" 2>/dev/null
}

ask() {
  curl --disable --silent --max-time 2 "$@"
}

status() {
  ask --insecure --output /dev/null --write-out "%{http_code}" "$@"
}

for host in ${hosts//,/ }; do
  case $host in
    *:*) kubelet="[$host]:10250" ;;
    *) kubelet=$host:10250 ;;
  esac

  if answers "$host" 10250 && test "$(status "https://$kubelet/pods")" != 401; then
    echo "$kubelet"
    exit 1
  fi
done

answers "$metadata" 80 || exit 0
token=$(ask --fail --request PUT --header "X-aws-ec2-metadata-token-ttl-seconds: 60" "http://$metadata/latest/api/token")

for path in meta-data/instance-id meta-data/iam/ meta-data/identity-credentials/ user-data dynamic/instance-identity/document; do
  if test "$(status --header "X-aws-ec2-metadata-token: $token" "http://$metadata/latest/$path")" != 404; then
    echo "$metadata/latest/$path"
    exit 1
  fi
done
