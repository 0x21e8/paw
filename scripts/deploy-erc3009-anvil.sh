#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "usage: $0 <rpc-url> [initial-holder] [initial-supply] [deployer-from]" >&2
  exit 1
fi

RPC_URL="$1"
INITIAL_HOLDER="${2:-0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266}"
INITIAL_SUPPLY="${3:-1000000000000}"
DEPLOYER_FROM="${4:-0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266}"

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ARTIFACT_PATH="$PROJECT_ROOT/tests/fixtures/erc3009_fixture.json"

if [[ ! -f "$ARTIFACT_PATH" ]]; then
  echo "fixture artifact not found at $ARTIFACT_PATH" >&2
  exit 1
fi

BYTECODE="$(jq -r '.bytecode' "$ARTIFACT_PATH")"
if [[ -z "$BYTECODE" || "$BYTECODE" == "null" ]]; then
  echo "fixture artifact missing bytecode" >&2
  exit 1
fi

strip_0x() {
  local value="$1"
  echo "${value#0x}"
}

pad_word() {
  local hex="$1"
  printf "%064s" "$hex" | tr ' ' '0'
}

encode_address_word() {
  local address
  address="$(strip_0x "$1" | tr '[:upper:]' '[:lower:]')"
  if [[ ${#address} -ne 40 ]]; then
    echo "invalid address: $1" >&2
    exit 1
  fi
  pad_word "$address"
}

encode_u256_word() {
  local value="$1"
  if [[ "$value" =~ ^0x ]]; then
    pad_word "$(strip_0x "$value")"
    return
  fi
  local as_hex
  as_hex="$(printf '%x' "$value")"
  pad_word "$as_hex"
}

json_rpc() {
  local method="$1"
  local params="$2"
  curl -sS -X POST "$RPC_URL" \
    -H 'Content-Type: application/json' \
    --data "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"${method}\",\"params\":${params}}"
}

DATA="0x$(strip_0x "$BYTECODE")$(encode_address_word "$INITIAL_HOLDER")$(encode_u256_word "$INITIAL_SUPPLY")"

SEND_RESULT="$(json_rpc "eth_sendTransaction" "[{\"from\":\"$DEPLOYER_FROM\",\"gas\":\"0x5b8d80\",\"data\":\"$DATA\"}]")"
TX_HASH="$(printf '%s' "$SEND_RESULT" | jq -r '.result')"
if [[ -z "$TX_HASH" || "$TX_HASH" == "null" ]]; then
  echo "failed to send deployment transaction: $SEND_RESULT" >&2
  exit 1
fi

CONTRACT_ADDRESS=""
for _ in $(seq 1 100); do
  RECEIPT="$(json_rpc "eth_getTransactionReceipt" "[\"$TX_HASH\"]")"
  CONTRACT_ADDRESS="$(printf '%s' "$RECEIPT" | jq -r '.result.contractAddress')"
  if [[ -n "$CONTRACT_ADDRESS" && "$CONTRACT_ADDRESS" != "null" ]]; then
    break
  fi
  sleep 0.1
done

if [[ -z "$CONTRACT_ADDRESS" || "$CONTRACT_ADDRESS" == "null" ]]; then
  echo "deployment receipt not available for tx $TX_HASH" >&2
  exit 1
fi

jq -n \
  --arg deployedTo "$CONTRACT_ADDRESS" \
  --arg transactionHash "$TX_HASH" \
  '{deployedTo:$deployedTo, transactionHash:$transactionHash}'
