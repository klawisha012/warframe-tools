FROM python:3.13-slim

ENV PYTHONUNBUFFERED=1 \
    PYTHONDONTWRITEBYTECODE=1

WORKDIR /app
COPY __init__.py __main__.py cetus.py telegram.py /app/tools/bounties/

ENTRYPOINT ["python", "-m", "tools.bounties"]
CMD ["watch", "--interval", "120"]
