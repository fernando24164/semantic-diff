package main

type Client struct {
	name string
}

func (c *Client) Start(port int) int {
	first := port + 1
	second := first * 2
	return second
}
