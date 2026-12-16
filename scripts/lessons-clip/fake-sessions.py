#!/usr/bin/env python3
"""fake-sessions.py <dir>: a fake Claude Code folder for recording the lessons clip.

Three made-up sessions of a made-up developer, in the shape Claude Code keeps them
(`projects/<folder>/<id>.jsonl`, one JSON message a line). They hold private-looking details on
purpose (names, a company, a password in a tool result): the clip shows that none of them reaches
the lessons. Nothing here is real.
"""
import json
import os
import sys
import time
import uuid


def session(root, folder, day, turns):
    os.makedirs(f"{root}/projects/{folder}", exist_ok=True)
    sid = str(uuid.uuid4())
    path = f"{root}/projects/{folder}/{sid}.jsonl"
    with open(path, "w", encoding="utf-8") as f:
        for i, (role, text) in enumerate(turns):
            stamp = f"2026-12-{day:02d}T{9 + i // 2:02d}:{(i * 7) % 60:02d}:00Z"
            if role == "tool":
                message = {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": text}]}
            elif role == "user":
                message = {"role": "user", "content": text}
            else:
                message = {"role": "assistant", "content": [{"type": "text", "text": text}]}
            kind = "assistant" if role == "assistant" else "user"
            f.write(json.dumps({"type": kind, "timestamp": stamp, "sessionId": sid, "message": message}) + "\n")
    when = time.mktime((2026, 12, day, 18, 0, 0, 0, 0, -1))
    os.utime(path, (when, when))


def main(root):
    session(root, "-home-dana-work-payments-api", 15, [
        ("user", "o checkout da Lojinha Acme caiu de novo às 3h, preciso entender o que houve antes da call com o cliente americano às 10h"),
        ("assistant", "Pelos logs, o pool de conexões do banco esgotou depois do deploy das 2h50. O retry sem backoff piorou tudo."),
        ("tool", "DB_URL=postgres://pay:FAKE-s3cret@10.0.0.4/pay  ERROR pool exhausted (max=20)"),
        ("user", "como eu explico isso em inglês pro Mike sem parecer que a culpa é toda nossa? eu travo nessas calls"),
        ("assistant", "Uma estrutura simples: o que aconteceu, o impacto, o que já foi corrigido, o que muda daqui pra frente."),
        ("user", "e se ele perguntar quando vai estar 100% resolvido? não quero prometer data"),
    ])
    session(root, "-home-dana-work-infra", 12, [
        ("user", "code review do PR do Raj: ele usou um lock global, quero sugerir outra coisa sem ser grosseira, em inglês"),
        ("assistant", "Você pode começar reconhecendo a ideia e depois propor a alternativa como pergunta."),
        ("user", "sempre fico na dúvida entre 'could you' e 'would you mind' nos comentários"),
        ("user", "e no standup amanhã preciso dizer que estou bloqueada esperando acesso ao cluster"),
    ])
    session(root, "-home-dana-pessoal-mudanca", 9, [
        ("user", "me ajuda a organizar a mudança pra Toronto em março: apartamento, banco, SIN"),
        ("assistant", "Vamos por etapas: documentos antes de viajar, primeira semana, primeiro mês."),
        ("user", "tenho medo da ligação pro landlord, não entendo nada quando falam rápido no telefone"),
    ])


if __name__ == "__main__":
    main(sys.argv[1])
