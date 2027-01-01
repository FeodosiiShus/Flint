#!/usr/bin/env bash
# Starts the adapter: nginx, which holds the key of the provider and passes requests on to it.
# Usage: ADAPTER_KEY=... ADAPTER_SECRET=... adapter.sh <folder> <port> <upstream host:port> <upstream path> <CA file>
# The folder gets the configuration with the key, so only the user who starts this can enter it.
set -euo pipefail
folder="$1" port="$2" upstream="$3" path="$4" ca="$5"
host="${upstream%%:*}"
install -d -m 700 "$folder"
umask 077
# A limit for the number of requests: a burst of this many, and then one a minute.
most="${ADAPTER_MOST_REQUESTS:-2000}"
cat > "${folder}/nginx.conf" <<CONF
pid ${folder}/nginx.pid;
error_log ${folder}/error.log warn;
events {}
http {
    client_body_temp_path ${folder}/body;
    proxy_temp_path ${folder}/proxy;
    fastcgi_temp_path ${folder}/fastcgi;
    uwsgi_temp_path ${folder}/uwsgi;
    scgi_temp_path ${folder}/scgi;
    # No header and no body ever reaches the log.
    log_format short '\$time_iso8601 \$request_method \$uri \$status \$request_length \$upstream_response_time';
    access_log ${folder}/access.log short;
    limit_req_zone \$server_name zone=run:1m rate=1r/m;

    upstream provider {
        server ${upstream};
        keepalive 16;
    }

    server {
        listen 127.0.0.1:${port};
        default_type application/json;
        client_max_body_size 32m;
        client_body_buffer_size 1m;

        # The token of a run is "<hash>.<time when it expires>", and the hash needs the secret.
        set \$token_hash "";
        set \$token_end "0";
        if (\$http_authorization ~ "^Bearer ([A-Za-z0-9_-]{22})\.([0-9]{1,12})\$") {
            set \$token_hash \$1;
            set \$token_end \$2;
        }
        secure_link "\$token_hash,\$token_end";
        secure_link_md5 "\$secure_link_expires ${ADAPTER_SECRET}";
        if (\$secure_link = "") {
            return 401 '{"type":"error","error":{"type":"authentication_error","message":"adapter: the token of this run is missing or wrong"}}';
        }
        if (\$secure_link = "0") {
            return 401 '{"type":"error","error":{"type":"authentication_error","message":"adapter: the token of this run has expired"}}';
        }

        proxy_http_version 1.1;
        proxy_set_header Connection "";
        proxy_set_header Host ${host};
        proxy_set_header Authorization "Bearer ${ADAPTER_KEY}";
        proxy_set_header x-api-key "";
        proxy_set_header Cookie "";
        proxy_ssl_server_name on;
        proxy_ssl_name ${host};
        proxy_ssl_verify on;
        proxy_ssl_trusted_certificate ${ca};
        # Answers go on as they come.
        proxy_buffering off;
        proxy_read_timeout 900s;
        proxy_send_timeout 900s;

        location = /v1/messages {
            limit_except POST { deny all; }
            limit_req zone=run burst=${most} nodelay;
            limit_req_status 403;
            proxy_pass https://provider${path}/v1/messages;
        }
        location = /v1/messages/count_tokens {
            limit_except POST { deny all; }
            limit_req zone=run burst=${most} nodelay;
            limit_req_status 403;
            proxy_pass https://provider${path}/v1/messages/count_tokens;
        }
        location / {
            return 404 '{"type":"error","error":{"type":"not_found_error","message":"adapter: this path is not passed on"}}';
        }
    }
}
CONF
nginx -p "$folder" -c "${folder}/nginx.conf" -e "${folder}/error.log"
