@cache
@logged
def load(key):
    value = key + 1
    return value * 2
