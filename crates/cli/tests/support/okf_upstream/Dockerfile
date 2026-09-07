FROM python:3.13.7-slim-bookworm@sha256:adafcc17694d715c905b4c7bebd96907a1fd5cf183395f0ebc4d3428bd22d92d

COPY requirements.txt /opt/okf/requirements.txt
RUN python -m pip install --disable-pip-version-check --no-cache-dir --no-deps --only-binary=:all: --require-hashes --timeout 30 --retries 1 -r /opt/okf/requirements.txt

COPY document.py /opt/okf/document.py
RUN echo '2edb22b6796b242f7cc9135b1722a9966052277b2698477b4545148f53990882  /opt/okf/document.py' | sha256sum --check

ENV PYTHONPATH=/opt/okf PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
WORKDIR /opt/okf
CMD ["python", "-c", "import time; print('okf-consumer-ready'); time.sleep(3600)"]
